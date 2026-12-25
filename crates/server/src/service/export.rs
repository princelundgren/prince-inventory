use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use prince_inventory_core::{
    ARCHIVE_FORMAT, ARCHIVE_VERSION, ArchiveChecker, ArchiveError, ArchivedItem, LastIds,
    MAX_ARCHIVE_JSON_BYTES, MAX_ARCHIVE_RECORD_BYTES,
};
use serde::Serialize;
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::types::Json;
use tempfile::{NamedTempFile, TempPath};
use tokio::io::{AsyncRead, AsyncWriteExt, ReadBuf};
use tokio_util::sync::CancellationToken;

use super::attachments::{attachment_from_row, run_to_completion, select_attachments};
use super::fields::{field_from_row, select_fields};
use super::items::item_from_row;
use super::locations::{location_from_row, select_locations};
use super::tags::tag_from_row;
use super::{Service, ServiceError, ServiceResult};

/// How many rows of one kind are in memory at a time.
const PAGE_ROWS: i64 = 500;
/// How much JSON is gathered before it is written.
const BUFFER_BYTES: usize = 64 * 1024;

const SELECT_ARCHIVED_ITEMS: &str = "SELECT id, name, description, quantity, location_id, extra, \
    archived, created_at, updated_at, \
    (SELECT json_group_array(tag_id ORDER BY tag_id) FROM item_tags WHERE item_id = items.id) \
    AS tag_ids FROM items WHERE id > ? ORDER BY id LIMIT ?";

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

impl Service {
    /// The archive's `inventory.json` of one snapshot, written to a temporary file in the
    /// attachments directory. The work ends early if this future is dropped.
    ///
    /// Fails with [`ServiceError::DamagedData`] if a record is one a restore would refuse.
    pub async fn export_inventory(&self) -> ServiceResult<Export> {
        let stop = CancellationToken::new();
        let _stop_when_dropped = stop.clone().drop_guard();
        let service = self.clone();
        run_to_completion(async move {
            let inventory = service.write_inventory(&stop).await?;
            Ok(Export::open(inventory)?)
        })
        .await
    }

    async fn write_inventory(&self, stop: &CancellationToken) -> ServiceResult<NamedTempFile> {
        // One snapshot for every read, so that what a record refers to is there.
        let mut tx = self.pool.begin().await?;
        let last_ids = last_ids(&mut tx).await?;
        let mut checker = ArchiveChecker::new(last_ids)?;
        let temporary = self.blobs.temp_file()?;
        let mut inventory = InventoryWriter::new(temporary, last_ids, MAX_ARCHIVE_JSON_BYTES)?;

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

        inventory
            .copy_section(
                &mut tx,
                stop,
                "location",
                select_locations!("WHERE id > ? ORDER BY id LIMIT ?"),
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
                select_attachments!("WHERE id > ? ORDER BY id LIMIT ?"),
                attachment_from_row,
                |attachment| checker.attachment(attachment),
            )
            .await?;

        checker.finish()?;
        inventory.finish(stop).await
    }
}

/// `inventory.json` as it is written, some records at a time.
struct InventoryWriter {
    file: tokio::fs::File,
    /// After `file`, which some systems need closed before it can be removed.
    temporary: NamedTempFile,
    page: Vec<u8>,
    written: u64,
    limit: u64,
    in_section: bool,
    first_in_section: bool,
}

impl InventoryWriter {
    fn new(temporary: NamedTempFile, last_ids: LastIds, limit: u64) -> io::Result<Self> {
        let last_ids = serde_json::to_string(&last_ids)?;
        let page = format!(
            r#"{{"format":"{ARCHIVE_FORMAT}","version":{ARCHIVE_VERSION},"last_ids":{last_ids}"#
        );
        Ok(Self {
            file: tokio::fs::File::from_std(temporary.reopen()?),
            temporary,
            page: page.into_bytes(),
            written: 0,
            limit,
            in_section: false,
            first_in_section: true,
        })
    }

    fn section(&mut self, name: &str) {
        if self.in_section {
            self.page.push(b']');
        }
        self.page.extend_from_slice(b",\"");
        self.page.extend_from_slice(name.as_bytes());
        self.page.extend_from_slice(b"\":[");
        self.in_section = true;
        self.first_in_section = true;
    }

    fn record(&mut self, name: &str, record: &impl Serialize) -> ServiceResult<()> {
        if !self.first_in_section {
            self.page.push(b',');
        }
        self.first_in_section = false;
        let start = self.page.len();
        serde_json::to_writer(&mut self.page, record).map_err(io::Error::from)?;
        if self.page.len() - start > MAX_ARCHIVE_RECORD_BYTES {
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
                if self.page.len() >= BUFFER_BYTES {
                    self.flush(stop).await?;
                }
            }
            self.flush(stop).await?;
            if rows.is_empty() {
                return Ok(());
            }
        }
    }

    /// Fails once the file would pass its limit, or if the export is to stop.
    async fn flush(&mut self, stop: &CancellationToken) -> ServiceResult<()> {
        if stop.is_cancelled() {
            return Err(io::Error::from(io::ErrorKind::Interrupted).into());
        }
        self.written += self.page.len() as u64;
        if self.written > self.limit {
            let reason = format!("it takes more than {} bytes", self.limit);
            return Err(damaged("inventory.json", &reason));
        }
        self.file.write_all(&self.page).await?;
        self.page.clear();
        Ok(())
    }

    async fn finish(mut self, stop: &CancellationToken) -> ServiceResult<NamedTempFile> {
        self.page.extend_from_slice(b"]}");
        self.flush(stop).await?;
        self.file.flush().await?;
        Ok(self.temporary)
    }
}

async fn last_ids(conn: &mut SqliteConnection) -> ServiceResult<LastIds> {
    let row = sqlx::query(
        "SELECT (SELECT seq FROM sqlite_sequence WHERE name = 'items') AS item, \
         (SELECT seq FROM sqlite_sequence WHERE name = 'locations') AS location, \
         (SELECT seq FROM sqlite_sequence WHERE name = 'tags') AS tag, \
         (SELECT seq FROM sqlite_sequence WHERE name = 'attachments') AS attachment",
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
    })
}

fn archived_item_from_row(row: &SqliteRow) -> Result<ArchivedItem, sqlx::Error> {
    Ok(ArchivedItem {
        item: item_from_row(row)?,
        tag_ids: row.try_get::<Json<_>, _>("tag_ids")?.0,
    })
}

/// Reports a row that cannot be read as a record as damaged data, not as a failed database.
fn stored<T>(name: &str, read: Result<T, sqlx::Error>) -> ServiceResult<T> {
    read.map_err(|error| match error {
        sqlx::Error::ColumnDecode { .. } | sqlx::Error::Decode(_) => {
            damaged(name, &error.to_string())
        }
        _ => error.into(),
    })
}

fn damaged(record: &str, reason: &str) -> ServiceError {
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
        let mut inventory = InventoryWriter::new(temporary, LastIds::default(), 200).unwrap();
        let stop = CancellationToken::new();
        inventory.section("items");

        let large = "a".repeat(MAX_ARCHIVE_RECORD_BYTES);
        let refused = inventory.record("item 1", &large).unwrap_err();
        assert_eq!(refused.to_string(), "item 1: it takes more than 1 MiB");
        inventory.page.clear();
        inventory.record("item 2", &"a".repeat(150)).unwrap();
        inventory.flush(&stop).await.unwrap();
        inventory.record("item 3", &"a".repeat(150)).unwrap();
        let refused = inventory.flush(&stop).await.unwrap_err();

        assert_eq!(
            refused.to_string(),
            "inventory.json: it takes more than 200 bytes"
        );
    }
}
