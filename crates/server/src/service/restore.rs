use std::collections::HashMap;
use std::io::{self, BufReader};

use prince_inventory_core::{
    ArchiveError, ArchiveRecord, ArchivedAttachment, ArchivedItem, ArchivedPerson, Comment,
    LastIds, Location, MAX_ARCHIVE_JSON_BYTES, MAX_ARCHIVE_PEOPLE, PersonId, PictureId,
    Sha256Digest, Tag, read_inventory, tag_name_key,
};
use sqlx::sqlite::SqliteConnection;
use sqlx::types::Json;
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::attachments::{mark_pending, run_to_completion};
use super::export::{UntilStopped, go_on};
use super::fields::insert_field;
use super::unpack::{Inventory, Unpacked, check_inventory, unpack};
use super::{Credential, Service, ServiceError, ServiceResult};
use crate::token::new_label_code;

/// How many records wait between reading and storing them.
const QUEUED_RECORDS: usize = 64;

/// An archive as it arrives, in a temporary file that goes when this is dropped.
#[derive(Debug)]
pub struct IncomingArchive {
    file: tokio::fs::File,
    /// After `file`, which some systems need closed before it can be removed.
    temporary: NamedTempFile,
    received: u64,
    limit: u64,
}

impl IncomingArchive {
    /// Adds the next bytes. Fails once there are more than the archive can have.
    pub async fn write(&mut self, bytes: &[u8]) -> ServiceResult<()> {
        self.received += bytes.len() as u64;
        if self.received > self.limit {
            return Err(ServiceError::ArchiveTooLarge(self.limit));
        }
        Ok(self.file.write_all(bytes).await?)
    }
}

impl Service {
    /// A place for an archive of at most `limit` bytes, as sent and as unpacked.
    pub fn receive_archive(&self, limit: u64) -> ServiceResult<IncomingArchive> {
        let temporary = self.blobs.temp_file()?;
        Ok(IncomingArchive {
            file: tokio::fs::File::from_std(temporary.reopen()?),
            temporary,
            received: 0,
            limit,
        })
    }

    /// Restores a `.tar.gz` of [`export_archive`](Self::export_archive), with every timestamp and
    /// every ID but those of people, who are matched by name: all of it or, on any failure,
    /// nothing. The work ends soon after this future is
    /// dropped, unless it is about to be committed.
    ///
    /// Fails with [`ServiceError::InventoryNotEmpty`] unless the inventory is empty or has the
    /// records of the archive already. Then no record changes, and its files are put back.
    pub async fn restore_archive(&self, archive: IncomingArchive) -> ServiceResult<()> {
        self.restore_archive_holding(archive, None, ()).await
    }

    /// As [`restore_archive`](Self::restore_archive), keeping `hold` for as long as the work runs,
    /// which can be a moment past the drop of this future. Fails with
    /// [`ServiceError::CallerGone`] if `caller` is no longer valid when the records are stored.
    pub(crate) async fn restore_archive_holding(
        &self,
        archive: IncomingArchive,
        caller: Option<Credential>,
        hold: impl Send + 'static,
    ) -> ServiceResult<()> {
        let stop = CancellationToken::new();
        let _stop_when_dropped = stop.clone().drop_guard();
        let service = self.clone();
        run_to_completion(async move {
            // Dropped last, after the temporary files.
            let _hold = hold;
            let unpacked = service.unpack_archive(archive, stop.clone()).await?;
            service.restore(unpacked, caller, stop).await
        })
        .await
    }

    async fn unpack_archive(
        &self,
        archive: IncomingArchive,
        stop: CancellationToken,
    ) -> ServiceResult<Unpacked> {
        let IncomingArchive {
            mut file,
            temporary,
            limit,
            ..
        } = archive;
        file.flush().await?;
        drop(file);
        let blobs = self.blobs.clone();
        blocking(move || unpack(temporary.reopen()?, &blobs, limit, &stop)).await
    }

    async fn restore(
        &self,
        Unpacked { inventory, files }: Unpacked,
        caller: Option<Credential>,
        stop: CancellationToken,
    ) -> ServiceResult<()> {
        // First, so that a restore of the same archive that is under way is seen once it is done.
        let _guard = self.blobs.lock().await;
        let mut conn = self.pool.acquire().await?;
        require_valid(&mut conn, caller.as_ref()).await?;
        let is_empty = is_empty(&mut conn).await?;
        drop(conn);
        if !is_empty {
            self.require_same(&inventory, stop.clone()).await?;
        }
        go_on(&stop)?;
        let digests = files.iter().map(|(digest, _)| digest.clone()).collect();
        // A file that is here already may be of another database, so a failure must not remove it.
        let added = self.blobs.missing(digests).await?;
        self.list_as_pending(&added).await?;
        let restored = async {
            self.blobs.place(files).await?;
            if is_empty {
                self.store_records(&inventory, caller, stop).await?;
            }
            Ok(())
        }
        .await;
        // Those no attachment names go: all of them after a failure, and otherwise one whose
        // attachment was deleted meanwhile.
        self.release_blobs(added).await;
        restored
    }

    /// Fails unless this inventory has the records of the archive, and has given out its last IDs.
    async fn require_same(
        &self,
        archived: &Inventory,
        stop: CancellationToken,
    ) -> ServiceResult<()> {
        let own = async {
            let (own, _) = self.write_inventory(&stop).await?;
            let stop = stop.clone();
            let compared = archived.compared;
            blocking(move || check_inventory(own, MAX_ARCHIVE_JSON_BYTES, compared, &stop)).await
        };
        match own.await {
            Ok(own)
                if own.records == archived.records
                    && given_out(archived.last_ids, own.last_ids) =>
            {
                Ok(())
            }
            // One that cannot be exported is no archive's.
            Ok(_) | Err(ServiceError::DamagedData(_) | ServiceError::InvalidArchive(_)) => {
                Err(ServiceError::InventoryNotEmpty)
            }
            Err(error) => Err(error),
        }
    }

    async fn list_as_pending(&self, digests: &[Sha256Digest]) -> ServiceResult<()> {
        let mut tx = self.begin_write().await?;
        for digest in digests {
            mark_pending(&mut tx, digest).await?;
        }
        Ok(tx.commit().await?)
    }

    async fn store_records(
        &self,
        inventory: &Inventory,
        caller: Option<Credential>,
        stop: CancellationToken,
    ) -> ServiceResult<()> {
        let mut tx = self.begin_write().await?;
        require_valid(&mut tx, caller.as_ref()).await?;
        if !is_empty(&mut tx).await? {
            return Err(ServiceError::InventoryNotEmpty);
        }
        // Until the commit, since a location can come before the one it is in.
        sqlx::query("PRAGMA defer_foreign_keys = ON")
            .execute(&mut *tx)
            .await?;
        // Suspend per-comment reindexing so many comments on one item are indexed once.
        let comments_trigger: String = sqlx::query_scalar(
            "SELECT sql FROM sqlite_schema WHERE type = 'trigger' AND name = 'comments_search_insert'",
        )
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("DROP TRIGGER comments_search_insert")
            .execute(&mut *tx)
            .await?;

        let (sender, mut records) = mpsc::channel(QUEUED_RECORDS);
        let content = inventory.content.reopen()?;
        let reading = tokio::task::spawn_blocking(move || {
            let content = BufReader::new(UntilStopped {
                content,
                stop: &stop,
            });
            let send = |(): &mut (), record| {
                // Fails once a record could not be stored, whose error is the one to report.
                sender.blocking_send(record).map_err(|_| ArchiveError {
                    record: "inventory.json".to_owned(),
                    reason: "its records are no longer stored".to_owned(),
                })
            };
            read_inventory(content, |_, _| Ok(()), send)
        });
        // From the archive's ID of each person to this server's.
        let mut people = HashMap::new();
        let mut stored = Ok(());
        while stored.is_ok()
            && let Some(record) = records.recv().await
        {
            stored = insert_record(&mut tx, record, &mut people).await;
        }
        drop(records);
        // Also after a failure, since some systems need the file closed before it can be removed.
        let read = reading.await.map_err(io::Error::from)?;
        stored?;
        // It was found good before, so what fails here is this server's own file.
        read.map_err(io::Error::other)?;

        sqlx::raw_sql(
            "DELETE FROM item_search WHERE rowid IN \
               (SELECT entity_id FROM comments WHERE entity_type = 'item'); \
             INSERT INTO item_search (rowid, name, description, tags, field_values, comments) \
             SELECT id, name, description, tags, field_values, comments FROM item_documents \
             WHERE id IN (SELECT entity_id FROM comments WHERE entity_type = 'item');",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(comments_trigger))
            .execute(&mut *tx)
            .await?;

        raise_last_ids(&mut tx, inventory.last_ids).await?;
        sqlx::query("DELETE FROM pending_blobs WHERE sha256 IN (SELECT sha256 FROM attachments)")
            .execute(&mut *tx)
            .await?;
        Ok(tx.commit().await?)
    }
}

async fn require_valid(
    conn: &mut SqliteConnection,
    caller: Option<&Credential>,
) -> ServiceResult<()> {
    if let Some(caller) = caller
        && !caller.is_valid(conn).await?
    {
        return Err(ServiceError::CallerGone);
    }
    Ok(())
}

/// Whether there is none of what an archive holds.
async fn is_empty(conn: &mut SqliteConnection) -> ServiceResult<bool> {
    let any: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM items) OR EXISTS (SELECT 1 FROM locations) \
         OR EXISTS (SELECT 1 FROM tags) OR EXISTS (SELECT 1 FROM attachments) \
         OR EXISTS (SELECT 1 FROM comments) OR EXISTS (SELECT 1 FROM extra_field_definitions)",
    )
    .fetch_one(conn)
    .await?;
    Ok(!any)
}

/// Whether none of the `wanted` IDs would be given out again after `own`.
fn given_out(wanted: LastIds, own: LastIds) -> bool {
    wanted.item <= own.item
        && wanted.location <= own.location
        && wanted.tag <= own.tag
        && wanted.attachment <= own.attachment
        && wanted.comment <= own.comment
}

async fn insert_record(
    conn: &mut SqliteConnection,
    record: ArchiveRecord,
    people: &mut HashMap<PersonId, PersonId>,
) -> ServiceResult<()> {
    match record {
        ArchiveRecord::Person(person) => {
            let id = match_or_add_person(conn, &person).await?;
            people.insert(person.id, id);
            Ok(())
        }
        ArchiveRecord::Field(field) => {
            insert_field(conn, field.entity_type, &field.key, &field.field).await
        }
        ArchiveRecord::Location(location) => insert_location(conn, &location).await,
        ArchiveRecord::Tag(tag) => insert_tag(conn, &tag).await,
        ArchiveRecord::Item(item) => insert_item(conn, &item).await,
        ArchiveRecord::Attachment(attachment) => insert_attachment(conn, &attachment).await,
        ArchiveRecord::Comment(comment) => insert_comment(conn, &comment, people).await,
    }
}

/// This server's ID of the person with that name, who is added without a way to sign in if there
/// is none. Fails if adding them would leave more people than an archive can list.
async fn match_or_add_person(
    conn: &mut SqliteConnection,
    person: &ArchivedPerson,
) -> ServiceResult<PersonId> {
    let name_key = person.name.to_lowercase();
    let known = sqlx::query_scalar("SELECT id FROM users WHERE name_key = ?")
        .bind(&name_key)
        .fetch_optional(&mut *conn)
        .await?;
    if let Some(id) = known {
        return Ok(PersonId(id));
    }
    // Never ID 1, which first-run setup gives to the first person.
    let id = sqlx::query_scalar(
        "INSERT INTO users (id, name, name_key, removed_at) SELECT \
         max(coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'users'), 0), 1) + 1, ?, ?, \
         iif(?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), NULL) \
         WHERE (SELECT COUNT(*) FROM users) < ? RETURNING id",
    )
    .bind(&person.name)
    .bind(name_key)
    .bind(person.removed)
    .bind(MAX_ARCHIVE_PEOPLE as i64)
    .fetch_optional(conn)
    .await?;
    id.map(PersonId).ok_or_else(|| {
        ServiceError::InvalidArchive(ArchiveError {
            record: format!("person '{}'", person.name),
            reason: format!("an archive can list at most {MAX_ARCHIVE_PEOPLE} people"),
        })
    })
}

async fn insert_location(conn: &mut SqliteConnection, location: &Location) -> ServiceResult<()> {
    sqlx::query(
        "INSERT INTO locations (id, name, parent_id, description, extra, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(location.id.0)
    .bind(&location.name)
    .bind(location.parent_id.map(|id| id.0))
    .bind(&location.description)
    .bind(Json(&location.extra))
    .bind(&location.created_at)
    .bind(&location.updated_at)
    .execute(conn)
    .await?;
    Ok(())
}

async fn insert_tag(conn: &mut SqliteConnection, tag: &Tag) -> ServiceResult<()> {
    sqlx::query("INSERT INTO tags (id, name, name_key) VALUES (?, ?, ?)")
        .bind(tag.id.0)
        .bind(&tag.name)
        .bind(tag_name_key(&tag.name))
        .execute(conn)
        .await?;
    Ok(())
}

async fn insert_item(
    conn: &mut SqliteConnection,
    ArchivedItem { item, tag_ids }: &ArchivedItem,
) -> ServiceResult<()> {
    // An archive from before version 6 records none.
    let code = match &item.code {
        Some(code) => code.clone(),
        None => new_label_code()?,
    };
    // Before the item, which is then indexed for search once, and not again for each tag.
    sqlx::query("INSERT INTO item_tags (item_id, tag_id) SELECT ?, value FROM json_each(?)")
        .bind(item.id.0)
        .bind(Json(tag_ids))
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO items (id, code, name, description, quantity, location_id, extra, archived, \
         picture, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(item.id.0)
    .bind(String::from(code))
    .bind(&item.name)
    .bind(&item.description)
    .bind(item.quantity.get())
    .bind(item.location_id.map(|id| id.0))
    .bind(Json(&item.extra))
    .bind(item.archived)
    .bind(item.picture.as_ref().map(PictureId::as_str))
    .bind(&item.created_at)
    .bind(&item.updated_at)
    .execute(conn)
    .await?;
    Ok(())
}

async fn insert_attachment(
    conn: &mut SqliteConnection,
    ArchivedAttachment {
        attachment,
        position,
    }: &ArchivedAttachment,
) -> ServiceResult<()> {
    sqlx::query(
        "INSERT INTO attachments (id, entity_type, entity_id, filename, mime_type, sha256, \
         size_bytes, created_at, position) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(attachment.id.0)
    .bind(attachment.target.entity_type().as_str())
    .bind(attachment.target.entity_id())
    .bind(attachment.filename.as_str())
    .bind(attachment.mime_type.as_str())
    .bind(attachment.sha256.as_str())
    .bind(attachment.size_bytes)
    .bind(&attachment.created_at)
    .bind(position)
    .execute(conn)
    .await?;
    Ok(())
}

async fn insert_comment(
    conn: &mut SqliteConnection,
    comment: &Comment,
    people: &HashMap<PersonId, PersonId>,
) -> ServiceResult<()> {
    let author = comment.author.as_ref().map(|author| {
        // It was checked to be listed, so this is this server's own file failing.
        let id = people
            .get(&author.id)
            .ok_or_else(|| io::Error::other(format!("person {} is not listed", author.id.0)))?;
        Ok::<_, io::Error>(id.0)
    });
    sqlx::query(
        "INSERT INTO comments (id, entity_type, entity_id, body, created_at, updated_at, \
         author_id) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(comment.id.0)
    .bind(comment.target.entity_type().as_str())
    .bind(comment.target.entity_id())
    .bind(&comment.body)
    .bind(&comment.created_at)
    .bind(&comment.updated_at)
    .bind(author.transpose()?)
    .execute(conn)
    .await?;
    Ok(())
}

/// Lets no ID up to these be given out again. A higher one this inventory has stays.
async fn raise_last_ids(conn: &mut SqliteConnection, last_ids: LastIds) -> ServiceResult<()> {
    for (table, last) in [
        ("items", last_ids.item),
        ("locations", last_ids.location),
        ("tags", last_ids.tag),
        ("attachments", last_ids.attachment),
        ("comments", last_ids.comment),
    ] {
        let raised = sqlx::query("UPDATE sqlite_sequence SET seq = max(seq, ?) WHERE name = ?")
            .bind(last)
            .bind(table)
            .execute(&mut *conn)
            .await?;
        // A table has no row until something was stored in it.
        if raised.rows_affected() == 0 {
            sqlx::query("INSERT INTO sqlite_sequence (name, seq) VALUES (?, ?)")
                .bind(table)
                .bind(last)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> ServiceResult<T> + Send + 'static,
) -> ServiceResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(io::Error::from)?
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use prince_inventory_core::{ApiKeyDraft, AttachmentTarget, ItemDraft, ItemId, Scope};
    use tokio::io::AsyncReadExt;

    use super::*;
    use crate::db;

    async fn service() -> (Service, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
        db::migrate(&pool).await.unwrap();
        (Service::open(pool, dir.path()).unwrap(), dir)
    }

    /// An archive with one item, which has a file.
    async fn archive_of_one_item() -> Vec<u8> {
        let (original, _dir) = self::service().await;
        original.create_item(&ItemDraft::new("saw")).await.unwrap();
        let target = AttachmentTarget::Item(ItemId(1));
        let attached = original.attach(target, "a.txt", "text/plain", "manual".into());
        attached.await.unwrap();
        let mut content = Vec::new();
        let mut export = original.export_archive().await.unwrap();
        export.read_to_end(&mut content).await.unwrap();
        content
    }

    async fn received(service: &Service, archive: &[u8]) -> IncomingArchive {
        let mut incoming = service.receive_archive(1 << 20).unwrap();
        incoming.write(archive).await.unwrap();
        incoming
    }

    async fn items(service: &Service) -> i64 {
        let filter = Default::default();
        let items = service.list_items(&filter, Default::default());
        items.await.unwrap().total
    }

    // The route asks for the caller before this, so only here can it end in between.
    #[tokio::test]
    async fn a_caller_that_ended_while_the_archive_was_unpacked_restores_nothing() {
        let (service, _dir) = service().await;
        service
            .set_first_password("correct horse battery")
            .await
            .unwrap();
        let session = service.start_session().await.unwrap();
        let draft = ApiKeyDraft {
            name: "backup".to_owned(),
            scope: Scope::Manage,
        };
        let key = service.create_api_key(&draft).await.unwrap();
        let archive = archive_of_one_item().await;
        let restore = async |caller: &Credential| {
            let archive = received(&service, &archive).await;
            let caller = Some(caller.clone());
            service.restore_archive_holding(archive, caller, ()).await
        };
        let by_session = Credential::Session(session.clone());
        let by_key = Credential::ApiKey(key.token);
        service.end_session(&session).await.unwrap();
        service.revoke_api_key(key.key.id).await.unwrap();

        for caller in [&by_session, &by_key] {
            let refused = restore(caller).await.unwrap_err();

            assert!(matches!(refused, ServiceError::CallerGone), "{refused}");
            // Directly, as when it ends after `restore` has asked for it.
            let incoming = received(&service, &archive).await;
            let stop = CancellationToken::new();
            let unpacked = service.unpack_archive(incoming, stop.clone()).await;
            let inventory = unpacked.unwrap().inventory;
            let caller = Some(caller.clone());
            let refused = service.store_records(&inventory, caller, stop).await;
            assert!(matches!(refused, Err(ServiceError::CallerGone)));
            assert_eq!(items(&service).await, 0);
        }
        let session = service.start_session().await.unwrap();
        restore(&Credential::Session(session)).await.unwrap();
        assert_eq!(items(&service).await, 1);
        let again = restore(&by_key).await.unwrap_err();
        assert!(matches!(again, ServiceError::CallerGone), "{again}");
        service.create_item(&ItemDraft::new("new")).await.unwrap();
        let other = restore(&by_key).await.unwrap_err();
        assert!(matches!(other, ServiceError::CallerGone), "{other}");
    }

    #[tokio::test]
    async fn a_restore_that_is_to_stop_changes_nothing() {
        let (service, _dir) = service().await;
        let archive = received(&service, &archive_of_one_item().await).await;
        let stop = CancellationToken::new();
        let unpacked = service.unpack_archive(archive, stop.clone()).await.unwrap();

        let there = service.blobs.path(&unpacked.files[0].0);
        std::fs::write(&there, "of another database").unwrap();
        stop.cancel();

        let late = received(&service, &archive_of_one_item().await).await;
        let late = service.unpack_archive(late, stop.clone()).await;
        let stopped = service.restore(unpacked, None, stop).await;
        // The archive is not to blame.
        assert!(matches!(late.unwrap_err(), ServiceError::Storage(_)));
        assert!(matches!(stopped.unwrap_err(), ServiceError::Storage(_)));
        assert_eq!(items(&service).await, 0);
        assert_eq!(std::fs::read(there).unwrap(), b"of another database");
    }

    #[tokio::test]
    async fn a_record_added_while_the_archive_was_unpacked_refuses_it() {
        let (service, _dir) = service().await;
        let archive = received(&service, &archive_of_one_item().await).await;
        let stop = CancellationToken::new();
        let unpacked = service.unpack_archive(archive, stop.clone()).await.unwrap();
        service.create_item(&ItemDraft::new("new")).await.unwrap();

        // Not through `restore`, which would find the item before the transaction.
        let refused = service.store_records(&unpacked.inventory, None, stop).await;

        let refused = refused.unwrap_err();
        assert!(matches!(refused, ServiceError::InventoryNotEmpty));
        assert_eq!(items(&service).await, 1);
    }

    #[tokio::test]
    async fn the_same_archive_again_waits_for_the_first_to_be_stored() {
        let (service, _dir) = service().await;
        let archive = archive_of_one_item().await;
        let stop = CancellationToken::new();
        let first = received(&service, &archive).await;
        let first = service.unpack_archive(first, stop.clone()).await.unwrap();
        let again = received(&service, &archive).await;
        let again = service.unpack_archive(again, stop.clone()).await.unwrap();

        let storing = service.blobs.lock().await;
        let mut again = std::pin::pin!(service.restore(again, None, stop.clone()));
        // Long enough to look at the inventory, if it did so before its turn.
        let early = tokio::time::timeout(Duration::from_millis(200), &mut again).await;
        assert!(early.is_err());
        let first = service.store_records(&first.inventory, None, stop).await;
        first.unwrap();
        drop(storing);

        again.await.unwrap();
        assert_eq!(items(&service).await, 1);
    }
}
