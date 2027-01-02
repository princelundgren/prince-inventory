use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::mem::{Discriminant, discriminant};

use flate2::read::GzDecoder;
use prince_inventory_core::{
    ArchiveChecker, ArchiveError, ArchiveRecord, Attachment, Comment, LabelCode, LastIds,
    MAX_ARCHIVE_JSON_BYTES, MAX_ARCHIVE_RECORD_BYTES, PersonId, Sha256Digest, read_inventory,
};
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempPath};
use tokio_util::sync::CancellationToken;

use super::export::{Hashing, UntilStopped, go_on, inventory_head};
use super::{ServiceError, ServiceResult};
use crate::blob::{BlobStore, digest_of};

const COPY_BYTES: usize = 64 * 1024;
const INVENTORY: &str = "inventory.json";
const FILES: &str = "attachments/";
/// What an export writes after the head when there are no records.
const EMPTY_SECTIONS: &str = r#","people":[],"fields":[],"locations":[],"tags":[],"items":[],"attachments":[],"comments":[]}"#;

/// An archive found good, with its files under temporary names.
#[derive(Debug)]
pub(super) struct Unpacked {
    pub(super) inventory: Inventory,
    /// Each file its attachments name, once
    pub(super) files: Vec<(Sha256Digest, TempPath)>,
}

/// What the digest of the records takes in of what older archives do not record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Compared {
    /// Who wrote each comment, recorded from version 5
    authors: bool,
    /// Each item's label code, recorded from version 6
    codes: bool,
}

impl Compared {
    const ALL: Self = Self {
        authors: true,
        codes: true,
    };
}

/// An `inventory.json` whose records fit together.
#[derive(Debug)]
pub(super) struct Inventory {
    /// The JSON itself
    pub(super) content: NamedTempFile,
    pub(super) last_ids: LastIds,
    /// The digest of the records as an export writes them, whatever the last IDs and the people.
    /// Of a comment's author only the name counts, ignoring case.
    pub(super) records: Sha256Digest,
    pub(super) compared: Compared,
    /// The size of each file the attachments name
    file_sizes: HashMap<Sha256Digest, u64>,
}

/// Unpacks the `.tar.gz` into temporary files and checks all of it. It can have at most `limit`
/// bytes unpacked.
pub(super) fn unpack(
    archive: impl Read,
    blobs: &BlobStore,
    limit: u64,
    stop: &CancellationToken,
) -> ServiceResult<Unpacked> {
    let too_large = Cell::new(false);
    let failure = Cell::new(None);
    let content = Limited {
        content: GzDecoder::new(OwnFile {
            content: UntilStopped {
                content: BufReader::new(archive),
                stop,
            },
            failure: &failure,
        }),
        left: limit,
        too_large: &too_large,
    };
    unpack_entries(content, blobs, stop).map_err(|error| {
        if too_large.get() {
            return ServiceError::ArchiveTooLarge(limit);
        }
        failure.take().map_or(error, ServiceError::Storage)
    })
}

fn unpack_entries(
    content: impl Read,
    blobs: &BlobStore,
    stop: &CancellationToken,
) -> ServiceResult<Unpacked> {
    let mut archive = tar::Archive::new(content);
    // Raw, so that an extended header is an entry like any other, and refused unread.
    let mut entries = archive.entries().map_err(unreadable)?.raw(true);

    let first = entries.next().transpose().map_err(unreadable)?;
    let mut first = first.ok_or_else(|| invalid("the archive", "it is empty"))?;
    if entry_name(&first)? != INVENTORY {
        return Err(invalid("the archive", "inventory.json is not first in it"));
    }
    if first.size() > MAX_ARCHIVE_JSON_BYTES {
        let reason = format!("it takes more than {MAX_ARCHIVE_JSON_BYTES} bytes");
        return Err(invalid(INVENTORY, &reason));
    }
    let mut json = blobs.temp_file()?;
    copy_entry(&mut first, json.as_file_mut())?;
    let inventory = check_inventory(json, MAX_ARCHIVE_JSON_BYTES, Compared::ALL, stop)?;

    let mut missing = inventory.file_sizes.clone();
    let mut files = Vec::new();
    for entry in entries {
        go_on(stop)?;
        let mut entry = entry.map_err(unreadable)?;
        let name = entry_name(&entry)?;
        let listed = name
            .strip_prefix(FILES)
            .and_then(|digest| Sha256Digest::parse(digest).ok())
            .and_then(|digest| missing.remove_entry(&digest));
        let Some((digest, size)) = listed else {
            let reason = "no attachment names it, or it is there twice";
            return Err(invalid(&format!("entry '{name}'"), reason));
        };
        if entry.size() != size {
            let reason = format!("it has {} bytes, not {size}", entry.size());
            return Err(invalid(&format!("file {}", digest.as_str()), &reason));
        }
        let mut file = blobs.temp_file()?;
        if copy_entry(&mut entry, file.as_file_mut())? != digest {
            let reason = "it does not match its digest";
            return Err(invalid(&format!("file {}", digest.as_str()), reason));
        }
        file.as_file().sync_all()?;
        // Closed here, since there can be more of them than files a process may have open.
        files.push((digest, file.into_temp_path()));
    }
    if let Some(digest) = missing.keys().next() {
        let name = format!("file {}", digest.as_str());
        return Err(invalid(&name, "it is missing"));
    }
    // To the end, where the checksum of the whole is.
    io::copy(&mut archive.into_inner(), &mut io::sink()).map_err(unreadable)?;
    Ok(Unpacked { inventory, files })
}

/// The name of a regular file.
fn entry_name<R: Read>(entry: &tar::Entry<'_, R>) -> ServiceResult<String> {
    let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
    if entry.header().entry_type() != tar::EntryType::Regular {
        return Err(invalid(
            &format!("entry '{name}'"),
            "it is not a plain file",
        ));
    }
    Ok(name)
}

/// Copies the whole entry and returns its digest.
fn copy_entry<R: Read>(
    entry: &mut tar::Entry<'_, R>,
    target: &mut impl Write,
) -> ServiceResult<Sha256Digest> {
    let size = entry.size();
    let mut content = Hashing {
        content: entry,
        hash: Sha256::new(),
    };
    let mut buffer = vec![0; COPY_BYTES];
    let mut copied = 0;
    loop {
        // Not `io::copy`, which does not say whether reading or writing failed.
        let count = content.read(&mut buffer).map_err(unreadable)?;
        if count == 0 {
            break;
        }
        target.write_all(&buffer[..count])?;
        copied += count as u64;
    }
    if copied != size {
        return Err(invalid("the archive", "it ends too early"));
    }
    Ok(digest_of(content.hash))
}

/// Holds an `inventory.json` to the rules of a restore. Its records can take at most `limit` bytes
/// in an export, which can be more than they take here. Its digest takes in what is `compared`,
/// less what its version does not record.
pub(super) fn check_inventory(
    content: NamedTempFile,
    limit: u64,
    compared: Compared,
    stop: &CancellationToken,
) -> ServiceResult<Inventory> {
    let failure = Cell::new(None);
    let reader = BufReader::new(OwnFile {
        content: UntilStopped {
            content: content.reopen()?,
            stop,
        },
        failure: &failure,
    });
    let begin = |version, last_ids| {
        let head = inventory_head(last_ids).map_err(|error| refused(error.to_string()))?;
        Ok(Check {
            exported_bytes: (head.len() + EMPTY_SECTIONS.len()) as u64,
            limit,
            section: None,
            last_ids,
            checker: ArchiveChecker::for_restore(version, last_ids)?,
            records: Sha256::new(),
            compared: Compared {
                authors: compared.authors && version >= 5,
                codes: compared.codes && version >= 6,
            },
            file_sizes: HashMap::new(),
        })
    };
    let check = read_inventory(reader, begin, Check::take).map_err(|error| {
        failure
            .take()
            .map_or(ServiceError::InvalidArchive(error), ServiceError::Storage)
    })?;
    check
        .checker
        .finish()
        .map_err(ServiceError::InvalidArchive)?;
    Ok(Inventory {
        content,
        last_ids: check.last_ids,
        records: digest_of(check.records),
        compared: check.compared,
        file_sizes: check.file_sizes,
    })
}

struct Check {
    /// How long the `inventory.json` of an export with the records so far is
    exported_bytes: u64,
    limit: u64,
    /// The kind of the last record
    section: Option<Discriminant<ArchiveRecord>>,
    last_ids: LastIds,
    checker: ArchiveChecker,
    records: Sha256,
    compared: Compared,
    file_sizes: HashMap<Sha256Digest, u64>,
}

impl Check {
    fn take(&mut self, mut record: ArchiveRecord) -> Result<(), ArchiveError> {
        let json = match &mut record {
            ArchiveRecord::Person(person) => {
                self.checker.person(person)?;
                serde_json::to_vec(person)
            }
            ArchiveRecord::Field(field) => {
                self.checker.field(field)?;
                serde_json::to_vec(field)
            }
            ArchiveRecord::Location(location) => {
                location.primary_image_id = None;
                self.checker.location(location)?;
                serde_json::to_vec(location)
            }
            ArchiveRecord::Tag(tag) => {
                self.checker.tag(tag)?;
                serde_json::to_vec(tag)
            }
            ArchiveRecord::Item(item) => {
                item.item.image_ids.clear();
                item.item.primary_image_id = None;
                self.checker.item(item)?;
                // An export of what is restored has a code here, which counts for its size.
                item.item
                    .code
                    .get_or_insert_with(|| LabelCode::from_random([0; 10]));
                serde_json::to_vec(item)
            }
            ArchiveRecord::Attachment(attachment) => {
                self.checker.attachment(attachment)?;
                self.expect_file(&attachment.attachment)?;
                serde_json::to_vec(attachment)
            }
            ArchiveRecord::Comment(comment) => {
                self.checker.comment(comment)?;
                serde_json::to_vec(comment)
            }
        };
        let json = json.map_err(|error| refused(error.to_string()))?;
        // An export writes what was left out here too, and has the same limit.
        if json.len() > MAX_ARCHIVE_RECORD_BYTES {
            return Err(refused("a record takes more than 1 MiB".to_owned()));
        }
        let section = Some(discriminant(&record));
        let comma = u64::from(self.section == section);
        self.section = section;
        self.exported_bytes += comma + json.len() as u64;
        if self.exported_bytes > self.limit {
            let limit = self.limit;
            return Err(refused(format!(
                "an export of it takes more than {limit} bytes"
            )));
        }
        // A restore gives people other IDs, and uses the person a server already has.
        match &record {
            ArchiveRecord::Person(_) => {}
            ArchiveRecord::Comment(comment) => {
                let compared = serde_json::to_vec(&as_compared(comment, self.compared));
                let compared = compared.map_err(|error| refused(error.to_string()))?;
                self.records.update(compared);
            }
            ArchiveRecord::Item(item) if !self.compared.codes => {
                let mut without_code = item.clone();
                without_code.item.code = None;
                let without_code = serde_json::to_vec(&without_code);
                let without_code = without_code.map_err(|error| refused(error.to_string()))?;
                self.records.update(without_code);
            }
            _ => self.records.update(&json),
        }
        Ok(())
    }

    fn expect_file(&mut self, attachment: &Attachment) -> Result<(), ArchiveError> {
        let size = attachment.size_bytes.unsigned_abs();
        let known = self.file_sizes.entry(attachment.sha256.clone());
        if *known.or_insert(size) != size {
            return Err(ArchiveError {
                record: format!("attachment {}", attachment.id.0),
                reason: "another one gives the same file another size".to_owned(),
            });
        }
        Ok(())
    }
}

/// The comment with nothing of its author but the name, ignoring case, or without the author.
fn as_compared(comment: &Comment, taken_in: Compared) -> Comment {
    let mut compared = comment.clone();
    if !taken_in.authors {
        compared.author = None;
    } else if let Some(author) = &mut compared.author {
        author.id = PersonId(0);
        author.name = author.name.to_lowercase();
        author.removed = false;
    }
    compared
}

/// A file of this server, whose failure is noted since it says nothing about the archive in it.
struct OwnFile<'a, R> {
    content: R,
    failure: &'a Cell<Option<io::Error>>,
}

impl<R: Read> Read for OwnFile<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.content.read(buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => {
                    let reported = io::Error::new(error.kind(), error.to_string());
                    self.failure.set(Some(error));
                    return Err(reported);
                }
                read => return read,
            }
        }
    }
}

/// Can be read up to a number of bytes, and notes when there are more.
struct Limited<'a, R> {
    content: R,
    left: u64,
    too_large: &'a Cell<bool>,
}

impl<R: Read> Read for Limited<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.content.read(buffer)?;
        match self.left.checked_sub(count as u64) {
            Some(left) => self.left = left,
            None => {
                self.too_large.set(true);
                return Err(io::Error::other("the archive is too large"));
            }
        }
        Ok(count)
    }
}

fn refused(reason: String) -> ArchiveError {
    ArchiveError {
        record: INVENTORY.to_owned(),
        reason,
    }
}

fn unreadable(error: io::Error) -> ServiceError {
    invalid("the archive", &format!("it cannot be read: {error}"))
}

fn invalid(record: &str, reason: &str) -> ServiceError {
    ServiceError::InvalidArchive(ArchiveError {
        record: record.to_owned(),
        reason: reason.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use prince_inventory_core::{AttachmentTarget, ItemDraft, ItemId};
    use serde_json::json;
    use tokio::io::AsyncReadExt;

    use super::*;
    use crate::db;
    use crate::service::Service;

    fn check(json: &str, limit: usize) -> ServiceResult<Inventory> {
        let mut content = NamedTempFile::new().unwrap();
        content.write_all(json.as_bytes()).unwrap();
        let stop = CancellationToken::new();
        check_inventory(content, limit as u64, Compared::ALL, &stop)
    }

    async fn service() -> (Service, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
        db::migrate(&pool).await.unwrap();
        (Service::open(pool, dir.path()).unwrap(), dir)
    }

    #[tokio::test]
    async fn records_are_limited_by_what_an_export_of_them_takes() {
        let (service, _dir) = service().await;
        // Sections with no record, with one and with several take different numbers of commas.
        service.create_tag("steel").await.unwrap();
        for name in ["saw", "drill", "file"] {
            service.create_item(&ItemDraft::new(name)).await.unwrap();
        }
        let mut exported = String::new();
        let mut export = service.export_inventory().await.unwrap();
        export.read_to_string(&mut exported).await.unwrap();
        let shorter = exported.replace(r#""location_id":null,"#, "");
        assert!(shorter.len() < exported.len());
        // Without the codes, which a restore makes and an export then writes.
        let mut older = exported.replace(r#""version":6"#, r#""version":5"#);
        let filter = Default::default();
        let items = service.list_items(&filter, Default::default()).await;
        for item in items.unwrap().items {
            let code = item.code.unwrap();
            older = older.replace(&format!(r#""code":"{}","#, code.as_str()), "");
        }
        assert!(!older.contains(r#""code""#));

        for json in [&exported, &shorter, &older] {
            check(json, exported.len()).unwrap();
            let limit = exported.len() - 1;
            let refused = check(json, limit).unwrap_err();

            let reason = format!("inventory.json: an export of it takes more than {limit} bytes");
            assert!(refused.to_string().ends_with(&reason), "{refused}");
        }
    }

    #[test]
    fn a_record_can_take_one_mebibyte_in_an_export_and_no_more() {
        const TIME: &str = "2026-01-31T13:45:00.000Z";
        const TAGS: std::ops::Range<i64> = 100_000..249_000;
        let last_ids = LastIds {
            item: 1,
            tag: TAGS.end,
            ..LastIds::default()
        };
        let head = inventory_head(last_ids).unwrap();
        let tags: Vec<_> = TAGS
            .map(|id| json!({"id": id, "name": id.to_string()}))
            .collect();
        let tags = json!(tags);
        let item = |description: String| {
            let item = json!({
                "id": 1, "code": "0000000001", "name": "saw", "description": description, "quantity": 1,
                "location_id": null, "extra": {}, "archived": false, "picture": null,
                "image_ids": [], "primary_image_id": null, "created_at": TIME, "updated_at": TIME, "tag_ids": TAGS.collect::<Vec<_>>(),
            });
            item.to_string()
        };
        let frame = item(String::new()).len();
        // Without the location, which an export writes, so that it is shorter here.
        let of_length = |length: usize| {
            let item = item("a".repeat(length - frame)).replace(r#""location_id":null,"#, "");
            format!(
                r#"{head},"people":[],"fields":[],"locations":[],"tags":{tags},"items":[{item}],"attachments":[],"comments":[]}}"#
            )
        };

        check(&of_length(MAX_ARCHIVE_RECORD_BYTES), 1 << 30).unwrap();
        let refused = check(&of_length(MAX_ARCHIVE_RECORD_BYTES + 1), 1 << 30).unwrap_err();

        let refused = refused.to_string();
        assert!(refused.contains("more than 1 MiB"), "{refused}");
    }

    #[test]
    fn a_failure_to_read_the_own_file_is_not_blamed_on_the_archive() {
        let content = NamedTempFile::new().unwrap();
        let stop = CancellationToken::new();
        stop.cancel();

        let failed = check_inventory(content, 1 << 30, Compared::ALL, &stop).unwrap_err();

        assert!(matches!(failed, ServiceError::Storage(_)), "{failed}");
    }

    struct InterruptedOnce(bool);

    impl Read for InterruptedOnce {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::replace(&mut self.0, true) {
                return Ok(0);
            }
            Err(io::ErrorKind::Interrupted.into())
        }
    }

    #[test]
    fn an_interrupted_read_is_not_a_failure() {
        let failure = Cell::new(None);
        let mut file = OwnFile {
            content: InterruptedOnce(false),
            failure: &failure,
        };

        assert_eq!(file.read(&mut [0; 8]).unwrap(), 0);
        assert!(failure.take().is_none());
    }

    struct StopWhenRead<'a> {
        content: &'a [u8],
        stop: &'a CancellationToken,
    }

    impl Read for StopWhenRead<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.stop.cancel();
            Read::read(&mut self.content, buffer)
        }
    }

    #[tokio::test]
    async fn a_stop_is_noticed_at_the_next_file() {
        let (service, _dir) = service().await;
        service.create_item(&ItemDraft::new("saw")).await.unwrap();
        let target = AttachmentTarget::Item(ItemId(1));
        let attached = service.attach(target, "a.txt", "text/plain", "manual".into());
        attached.await.unwrap();
        let mut archive = Vec::new();
        let mut export = service.export_archive().await.unwrap();
        export.read_to_end(&mut archive).await.unwrap();
        let mut content = Vec::new();
        io::copy(&mut GzDecoder::new(&archive[..]), &mut content).unwrap();
        let mut entries = tar::Archive::new(&content[..]);
        let file = entries.entries().unwrap().nth(1).unwrap().unwrap();
        let (json, file) = content.split_at(file.raw_header_position() as usize);
        let stop = CancellationToken::new();

        let file = StopWhenRead {
            content: file,
            stop: &stop,
        };
        let content = Read::chain(json, file);
        let stopped = unpack_entries(content, &service.blobs, &stop).err();

        assert!(matches!(stopped, Some(ServiceError::Storage(_))));
    }
}
