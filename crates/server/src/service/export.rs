use std::fs::File;
use std::io::{self, Read, Write};
use std::pin::Pin;
use std::task::{Context, Poll};

use flate2::Compression;
use flate2::write::GzEncoder;
use prince_inventory_core::{
    ARCHIVE_FORMAT, ARCHIVE_VERSION, ArchiveChecker, ArchiveError, ArchivedAttachment,
    ArchivedItem, AttachmentId, Comment, CommentId, CommentTarget, LastIds, MAX_ARCHIVE_JSON_BYTES,
    MAX_ARCHIVE_RECORD_BYTES, Sha256Digest,
};
use serde::{Serialize, Serializer};
use sha2::{Digest, Sha256};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::types::Json;
use tempfile::{NamedTempFile, TempPath};
use tokio::io::{AsyncRead, AsyncWriteExt, ReadBuf};
use tokio_util::sync::CancellationToken;

use super::attachments::{attachment_from_row, run_to_completion};
use super::comments::{comment_from_row, select_comments};
use super::fields::{field_from_row, select_fields};
use super::items::item_from_row;
use super::locations::location_from_row;
use super::tags::tag_from_row;
use super::{Service, ServiceError, ServiceResult};
use crate::blob::{BlobStore, digest_of};

/// How many rows of one kind are in memory at a time.
pub(super) const PAGE_ROWS: i64 = 500;
/// How much of an export is gathered before it is written.
const BUFFER_BYTES: usize = 64 * 1024;

/// `image_ids` and `primary_image_id` are derived from `attachments`; archive exports always
/// write `[]` and `null` and restores ignore them.
const SELECT_ARCHIVED_LOCATIONS: &str = "SELECT id, name, parent_id, description, extra, \
    NULL AS primary_image_id, created_at, updated_at \
    FROM locations WHERE id > ? ORDER BY id LIMIT ?";

const SELECT_ARCHIVED_ITEMS: &str = "SELECT id, name, description, quantity, location_id, extra, \
    archived, picture, '[]' AS image_ids, created_at, updated_at, \
    (SELECT json_group_array(tag_id ORDER BY tag_id) FROM item_tags WHERE item_id = items.id) \
    AS tag_ids FROM items WHERE id > ? ORDER BY id LIMIT ?";

const SELECT_ARCHIVED_ATTACHMENTS: &str = "SELECT id, entity_type, entity_id, filename, \
    mime_type, sha256, size_bytes, created_at, position FROM attachments \
    WHERE id > ? ORDER BY id LIMIT ?";

/// A finished export, read from a temporary file that goes when this is dropped.
#[derive(Debug)]
pub struct Export {
    file: tokio::fs::File,
    size_bytes: u64,
    /// After `file`, which some systems need closed before it can be removed.
    _path: TempPath,
}

impl Export {
    fn open(temporary: NamedTempFile) -> io::Result<Self> {
        let file = temporary.reopen()?;
        Ok(Self {
            size_bytes: file.metadata()?.len(),
            file: tokio::fs::File::from_std(file),
            _path: temporary.into_temp_path(),
        })
    }

    pub fn size_bytes(&self) -> u64 {
        self.size_bytes
    }
}

impl AsyncRead for Export {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.file).poll_read(cx, buffer)
    }
}

/// What an attachment says about its file.
pub(super) struct StoredFile {
    attachment: AttachmentId,
    digest: Sha256Digest,
    size_bytes: i64,
}

impl Service {
    /// The whole inventory of one snapshot as a `.tar.gz`: `inventory.json`, then each file once
    /// as `attachments/<sha256>`. It is written to a temporary file in the attachments directory.
    /// Uploads and deletions go on meanwhile, and no file is removed until it is done. The work
    /// ends soon after this future is dropped.
    ///
    /// Fails with [`ServiceError::DamagedData`] if a record or file is one a restore would refuse.
    pub async fn export_archive(&self) -> ServiceResult<Export> {
        Ok(self.export_archive_holding(()).await?.0)
    }

    /// As [`export_archive`](Self::export_archive), keeping `hold` for as long as the work runs,
    /// which can be a moment past the drop of this future, and handing it back with the result.
    pub(crate) async fn export_archive_holding<H: Send + 'static>(
        &self,
        hold: H,
    ) -> ServiceResult<(Export, H)> {
        let stop = CancellationToken::new();
        let _stop_when_dropped = stop.clone().drop_guard();
        let service = self.clone();
        run_to_completion(async move {
            // Before the snapshot, so that no file it names can be removed.
            service.keep_files().await;
            let writer = service.clone();
            // On a task of its own, so that a panic in it cannot leave the files kept for good.
            let archive = run_to_completion(async move { writer.write_archive(stop).await }).await;
            service.stop_keeping_files().await;
            Ok((Export::open(archive?)?, hold))
        })
        .await
    }

    /// Today in UTC, as `YYYY-MM-DD`.
    pub(crate) async fn today(&self) -> ServiceResult<String> {
        let today = sqlx::query_scalar("SELECT date('now')");
        Ok(today.fetch_one(&self.pool).await?)
    }

    async fn keep_files(&self) {
        let _guard = self.blobs.lock().await;
        self.blobs.keep_files();
    }

    async fn stop_keeping_files(&self) {
        let _guard = self.blobs.lock().await;
        if self.blobs.stop_keeping()
            && let Err(error) = self.release_pending().await
        {
            tracing::warn!(%error, "failed to remove unused files after an export");
        }
    }

    async fn write_archive(&self, stop: CancellationToken) -> ServiceResult<NamedTempFile> {
        let (inventory, files) = self.write_inventory(&stop).await?;
        let archive = self.blobs.temp_file()?;
        let blobs = self.blobs.clone();
        tokio::task::spawn_blocking(move || pack(archive, inventory, files, &blobs, &stop))
            .await
            .map_err(io::Error::from)?
    }

    /// The archive's `inventory.json` of one snapshot, written to a temporary file in the
    /// attachments directory. The work ends early if this future is dropped.
    ///
    /// Fails with [`ServiceError::DamagedData`] if a record is one a restore would refuse.
    pub async fn export_inventory(&self) -> ServiceResult<Export> {
        Ok(self.export_inventory_holding(()).await?.0)
    }

    /// As [`export_inventory`](Self::export_inventory), with `hold` as in
    /// [`export_archive_holding`](Self::export_archive_holding).
    pub(crate) async fn export_inventory_holding<H: Send + 'static>(
        &self,
        hold: H,
    ) -> ServiceResult<(Export, H)> {
        self.export_file_holding(hold, |service, stop| async move {
            Ok(service.write_inventory(&stop).await?.0)
        })
        .await
    }

    /// The export that `write` makes, which is told to stop once this future is dropped. `hold` is
    /// as in [`export_archive_holding`](Self::export_archive_holding).
    pub(super) async fn export_file_holding<H, F>(
        &self,
        hold: H,
        write: impl FnOnce(Self, CancellationToken) -> F + Send + 'static,
    ) -> ServiceResult<(Export, H)>
    where
        H: Send + 'static,
        F: Future<Output = ServiceResult<NamedTempFile>> + Send,
    {
        let stop = CancellationToken::new();
        let _stop_when_dropped = stop.clone().drop_guard();
        let service = self.clone();
        run_to_completion(async move {
            let written = write(service, stop).await?;
            Ok((Export::open(written)?, hold))
        })
        .await
    }

    pub(super) async fn write_inventory(
        &self,
        stop: &CancellationToken,
    ) -> ServiceResult<(NamedTempFile, Vec<StoredFile>)> {
        // One snapshot for every read, so that what a record refers to is there.
        let mut tx = self.pool.begin().await?;
        let last_ids = last_ids(&mut tx).await?;
        let mut checker = ArchiveChecker::new(last_ids)?;
        let file = ExportFile::new(
            "inventory.json",
            self.blobs.temp_file()?,
            MAX_ARCHIVE_JSON_BYTES,
        )?;
        let mut inventory = InventoryWriter::new(file, last_ids)?;

        inventory.section("fields");
        // At most a hundred for each entity type, so they are not paged.
        let rows = sqlx::query(select_fields!("ORDER BY entity_type, sort_order, key"))
            .fetch_all(&mut *tx)
            .await?;
        for row in &rows {
            let entity: String = stored("field", row.try_get("entity_type"))?;
            let key: String = stored(&format!("{entity} field"), row.try_get("key"))?;
            let name = format!("{entity} field '{key}'");
            let field = stored(&name, field_from_row(row))?;
            checker.field(&field)?;
            inventory.record(&name, &field)?;
        }

        let mut files = Vec::new();
        inventory
            .copy_section(
                &mut tx,
                stop,
                "location",
                SELECT_ARCHIVED_LOCATIONS,
                location_from_row,
                |location| checker.location(location),
            )
            .await?;
        inventory
            .copy_section(
                &mut tx,
                stop,
                "tag",
                "SELECT id, name FROM tags WHERE id > ? ORDER BY id LIMIT ?",
                tag_from_row,
                |tag| checker.tag(tag),
            )
            .await?;
        inventory
            .copy_section(
                &mut tx,
                stop,
                "item",
                SELECT_ARCHIVED_ITEMS,
                archived_item_from_row,
                |item| checker.item(item),
            )
            .await?;
        inventory
            .copy_section(
                &mut tx,
                stop,
                "attachment",
                SELECT_ARCHIVED_ATTACHMENTS,
                archived_attachment_from_row,
                |archived| {
                    let attachment = &archived.attachment;
                    files.push(StoredFile {
                        attachment: attachment.id,
                        digest: attachment.sha256.clone(),
                        size_bytes: attachment.size_bytes,
                    });
                    checker.attachment(archived)
                },
            )
            .await?;
        inventory
            .copy_section(
                &mut tx,
                stop,
                "comment",
                select_comments!("WHERE id > ? ORDER BY id LIMIT ?"),
                |row| comment_from_row(row).map(ArchivedComment),
                |archived| checker.comment(&archived.0),
            )
            .await?;

        checker.finish()?;
        Ok((inventory.finish(stop).await?, files))
    }
}

/// A comment as archive version 4 has it, without its author.
struct ArchivedComment(Comment);

impl Serialize for ArchivedComment {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Members<'a> {
            id: CommentId,
            #[serde(flatten)]
            target: CommentTarget,
            body: &'a str,
            created_at: &'a str,
            updated_at: &'a str,
        }
        // Names every field, so that a new one is not left out unnoticed.
        let Comment {
            id,
            target,
            body,
            created_at,
            updated_at,
            author: _,
        } = &self.0;
        let members = Members {
            id: *id,
            target: *target,
            body,
            created_at,
            updated_at,
        };
        members.serialize(serializer)
    }
}

/// The `inventory.json` of these last IDs up to its first section.
pub(super) fn inventory_head(last_ids: LastIds) -> io::Result<String> {
    let last_ids = serde_json::to_string(&last_ids)?;
    Ok(format!(
        r#"{{"format":"{ARCHIVE_FORMAT}","version":{ARCHIVE_VERSION},"last_ids":{last_ids}"#
    ))
}

/// An export as it is written to its temporary file, some of it at a time.
pub(super) struct ExportFile {
    name: &'static str,
    file: tokio::fs::File,
    /// After `file`, which some systems need closed before it can be removed.
    temporary: NamedTempFile,
    /// What the next flush writes.
    pub(super) buffer: Vec<u8>,
    written: u64,
    limit: u64,
}

impl ExportFile {
    /// `name` is what an error calls the file.
    pub(super) fn new(
        name: &'static str,
        temporary: NamedTempFile,
        limit: u64,
    ) -> io::Result<Self> {
        Ok(Self {
            name,
            file: tokio::fs::File::from_std(temporary.reopen()?),
            temporary,
            buffer: Vec::new(),
            written: 0,
            limit,
        })
    }

    pub(super) async fn flush_if_full(&mut self, stop: &CancellationToken) -> ServiceResult<()> {
        if self.buffer.len() >= BUFFER_BYTES {
            self.flush(stop).await?;
        }
        Ok(())
    }

    /// Fails once the file would pass its limit, or if the export is to stop.
    pub(super) async fn flush(&mut self, stop: &CancellationToken) -> ServiceResult<()> {
        go_on(stop)?;
        self.written += self.buffer.len() as u64;
        if self.written > self.limit {
            let reason = format!("it takes more than {} bytes", self.limit);
            return Err(damaged(self.name, &reason));
        }
        self.file.write_all(&self.buffer).await?;
        self.buffer.clear();
        Ok(())
    }

    pub(super) async fn finish(mut self, stop: &CancellationToken) -> ServiceResult<NamedTempFile> {
        self.flush(stop).await?;
        self.file.flush().await?;
        Ok(self.temporary)
    }
}

/// `inventory.json` as it is written, some records at a time.
struct InventoryWriter {
    file: ExportFile,
    in_section: bool,
    first_in_section: bool,
}

impl InventoryWriter {
    fn new(mut file: ExportFile, last_ids: LastIds) -> io::Result<Self> {
        file.buffer
            .extend_from_slice(inventory_head(last_ids)?.as_bytes());
        Ok(Self {
            file,
            in_section: false,
            first_in_section: true,
        })
    }

    fn section(&mut self, name: &str) {
        if self.in_section {
            self.file.buffer.push(b']');
        }
        self.file.buffer.extend_from_slice(b",\"");
        self.file.buffer.extend_from_slice(name.as_bytes());
        self.file.buffer.extend_from_slice(b"\":[");
        self.in_section = true;
        self.first_in_section = true;
    }

    fn record(&mut self, name: &str, record: &impl Serialize) -> ServiceResult<()> {
        if !self.first_in_section {
            self.file.buffer.push(b',');
        }
        self.first_in_section = false;
        let start = self.file.buffer.len();
        serde_json::to_writer(&mut self.file.buffer, record).map_err(io::Error::from)?;
        if self.file.buffer.len() - start > MAX_ARCHIVE_RECORD_BYTES {
            return Err(damaged(name, "it takes more than 1 MiB"));
        }
        Ok(())
    }

    /// Writes the section `{kind}s` from `sql`, which takes the ID to go on after and how many
    /// rows to read.
    async fn copy_section<T: Serialize>(
        &mut self,
        conn: &mut SqliteConnection,
        stop: &CancellationToken,
        kind: &str,
        sql: &'static str,
        read: impl Fn(&SqliteRow) -> Result<T, sqlx::Error>,
        mut check: impl FnMut(&T) -> Result<(), ArchiveError>,
    ) -> ServiceResult<()> {
        self.section(&format!("{kind}s"));
        let mut after = i64::MIN;
        loop {
            let rows = sqlx::query(sql)
                .bind(after)
                .bind(PAGE_ROWS)
                .fetch_all(&mut *conn)
                .await?;
            for row in &rows {
                after = row.try_get("id")?;
                let name = format!("{kind} {after}");
                let record = stored(&name, read(row))?;
                check(&record)?;
                self.record(&name, &record)?;
                self.file.flush_if_full(stop).await?;
            }
            self.file.flush(stop).await?;
            if rows.is_empty() {
                return Ok(());
            }
        }
    }

    async fn finish(mut self, stop: &CancellationToken) -> ServiceResult<NamedTempFile> {
        self.file.buffer.extend_from_slice(b"]}");
        self.file.finish(stop).await
    }
}

/// Writes the `.tar.gz` of `inventory` and `files` into `archive`.
fn pack(
    archive: NamedTempFile,
    inventory: NamedTempFile,
    mut files: Vec<StoredFile>,
    blobs: &BlobStore,
    stop: &CancellationToken,
) -> ServiceResult<NamedTempFile> {
    let mut tar = tar::Builder::new(GzEncoder::new(archive.as_file(), Compression::default()));
    let json = inventory.reopen()?;
    let size = json.metadata()?.len();
    let json = UntilStopped {
        content: json,
        stop,
    };
    append(&mut tar, "inventory.json", size, json)?;
    drop(inventory);
    files.sort_by(|a, b| {
        (a.digest.as_str(), a.attachment.0).cmp(&(b.digest.as_str(), b.attachment.0))
    });
    for same_content in files.chunk_by(|a, b| a.digest == b.digest) {
        go_on(stop)?;
        append_file(&mut tar, blobs, same_content, stop)?;
    }
    tar.into_inner()?.finish()?;
    Ok(archive)
}

/// Adds the one file of these attachments, which share a digest, if it is what each of them says.
fn append_file(
    tar: &mut tar::Builder<impl Write>,
    blobs: &BlobStore,
    attachments: &[StoredFile],
    stop: &CancellationToken,
) -> ServiceResult<()> {
    let first = &attachments[0];
    let refuse = |file: &StoredFile, reason: &str| {
        damaged(&format!("attachment {}", file.attachment.0), reason)
    };
    let content = match File::open(blobs.path(&first.digest)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(refuse(first, "its file is missing"));
        }
        content => content?,
    };
    let length = content.metadata()?.len();
    let wrong_size = |file: &&StoredFile| u64::try_from(file.size_bytes) != Ok(length);
    if let Some(wrong) = attachments.iter().find(wrong_size) {
        let reason = format!("its file has {length} bytes, not {}", wrong.size_bytes);
        return Err(refuse(wrong, &reason));
    }
    let mut content = Hashing {
        content: UntilStopped { content, stop },
        hash: Sha256::new(),
    };
    let name = format!("attachments/{}", first.digest.as_str());
    append(tar, &name, length, &mut content)?;
    if digest_of(content.hash) != first.digest {
        return Err(refuse(first, "its file does not match its digest"));
    }
    Ok(())
}

/// A regular file that only its owner can read, with nothing about who or when.
fn append(
    tar: &mut tar::Builder<impl Write>,
    name: &str,
    size: u64,
    content: impl Read,
) -> io::Result<()> {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_mode(0o600);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_size(size);
    tar.append_data(&mut header, name, content)
}

/// Hashes what is read through it.
pub(super) struct Hashing<R> {
    pub(super) content: R,
    pub(super) hash: Sha256,
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.content.read(buffer)?;
        self.hash.update(&buffer[..count]);
        Ok(count)
    }
}

/// Can be read until the work is to stop.
pub(super) struct UntilStopped<'a, R> {
    pub(super) content: R,
    pub(super) stop: &'a CancellationToken,
}

impl<R: Read> Read for UntilStopped<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        go_on(self.stop)?;
        self.content.read(buffer)
    }
}

/// Fails once the work is to stop.
pub(super) fn go_on(stop: &CancellationToken) -> io::Result<()> {
    if stop.is_cancelled() {
        return Err(io::Error::other("the work was stopped"));
    }
    Ok(())
}

async fn last_ids(conn: &mut SqliteConnection) -> ServiceResult<LastIds> {
    let row = sqlx::query(
        "SELECT (SELECT seq FROM sqlite_sequence WHERE name = 'items') AS item, \
         (SELECT seq FROM sqlite_sequence WHERE name = 'locations') AS location, \
         (SELECT seq FROM sqlite_sequence WHERE name = 'tags') AS tag, \
         (SELECT seq FROM sqlite_sequence WHERE name = 'attachments') AS attachment, \
         (SELECT seq FROM sqlite_sequence WHERE name = 'comments') AS comment",
    )
    .fetch_one(conn)
    .await?;
    let last = |kind| -> ServiceResult<i64> {
        let last: Option<i64> = stored(&format!("last {kind} ID"), row.try_get(kind))?;
        Ok(last.unwrap_or(0))
    };
    Ok(LastIds {
        item: last("item")?,
        location: last("location")?,
        tag: last("tag")?,
        attachment: last("attachment")?,
        comment: last("comment")?,
    })
}

fn archived_attachment_from_row(row: &SqliteRow) -> Result<ArchivedAttachment, sqlx::Error> {
    Ok(ArchivedAttachment {
        attachment: attachment_from_row(row)?,
        position: row.try_get("position")?,
    })
}

fn archived_item_from_row(row: &SqliteRow) -> Result<ArchivedItem, sqlx::Error> {
    Ok(ArchivedItem {
        item: item_from_row(row)?,
        tag_ids: row.try_get::<Json<_>, _>("tag_ids")?.0,
    })
}

/// Reports a row that cannot be read as a record as damaged data, not as a failed database.
pub(super) fn stored<T>(name: &str, read: Result<T, sqlx::Error>) -> ServiceResult<T> {
    read.map_err(|error| match error {
        sqlx::Error::ColumnDecode { .. } | sqlx::Error::Decode(_) => {
            damaged(name, &error.to_string())
        }
        _ => error.into(),
    })
}

pub(super) fn damaged(record: &str, reason: &str) -> ServiceError {
    ServiceError::DamagedData(ArchiveError {
        record: record.to_owned(),
        reason: reason.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn inventory_json_and_each_of_its_records_have_a_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let temporary = NamedTempFile::new_in(dir.path()).unwrap();
        let file = ExportFile::new("inventory.json", temporary, 200).unwrap();
        let mut inventory = InventoryWriter::new(file, LastIds::default()).unwrap();
        let stop = CancellationToken::new();
        inventory.section("items");

        let large = "a".repeat(MAX_ARCHIVE_RECORD_BYTES);
        let refused = inventory.record("item 1", &large).unwrap_err();
        assert_eq!(refused.to_string(), "item 1: it takes more than 1 MiB");
        inventory.file.buffer.clear();
        inventory.record("item 2", &"a".repeat(150)).unwrap();
        inventory.file.flush(&stop).await.unwrap();
        inventory.record("item 3", &"a".repeat(150)).unwrap();
        let refused = inventory.file.flush(&stop).await.unwrap_err();

        assert_eq!(
            refused.to_string(),
            "inventory.json: it takes more than 200 bytes"
        );
    }
}
