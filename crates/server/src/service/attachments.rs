use std::collections::HashSet;
use std::future::Future;
use std::io::ErrorKind;

use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, Filename, ItemId, LocationId, MimeType, Page,
    PageRequest, Sha256Digest, ThumbnailSize, inline_image_mime,
};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use tokio::io::AsyncReadExt;

use super::{Entity, Service, ServiceError, ServiceResult, Thumbnail, require};
use crate::blob::with_digest;
use crate::thumbnails::ThumbnailError;

macro_rules! select_attachments {
    ($tail:literal) => {
        concat!(
            "SELECT id, entity_type, entity_id, filename, mime_type, sha256, size_bytes, ",
            "created_at FROM attachments ",
            $tail
        )
    };
}

/// The ID of the oldest inline image of one item or location.
macro_rules! first_image_id_sql {
    ($entity_type:literal, $owner_id:literal) => {
        concat!(
            "(SELECT a.id FROM attachments a ",
            "WHERE a.entity_type = '",
            $entity_type,
            "' AND a.entity_id = ",
            $owner_id,
            " AND lower(trim(CASE WHEN instr(a.mime_type, ';') > 0 ",
            "THEN substr(a.mime_type, 1, instr(a.mime_type, ';') - 1) ",
            "ELSE a.mime_type END)) ",
            "IN ('image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif') ",
            "ORDER BY a.id ASC LIMIT 1)"
        )
    };
}
pub(super) use first_image_id_sql;
pub(super) use select_attachments;

impl Service {
    /// Stores the file, once per distinct content, and links it to the target.
    pub async fn attach(
        &self,
        target: AttachmentTarget,
        filename: &str,
        mime_type: &str,
        bytes: Vec<u8>,
    ) -> ServiceResult<Attachment> {
        self.attach_holding(target, filename, mime_type, bytes, ())
            .await
    }

    /// As [`Service::attach`], dropping `hold` only once `bytes` are dropped, which can be after
    /// the caller has stopped waiting.
    pub(crate) async fn attach_holding(
        &self,
        target: AttachmentTarget,
        filename: &str,
        mime_type: &str,
        bytes: Vec<u8>,
        hold: impl Send + 'static,
    ) -> ServiceResult<Attachment> {
        let filename = Filename::parse(filename)?;
        let mime_type = MimeType::parse(mime_type)?;
        let service = self.clone();
        run_to_completion(async move {
            let size = bytes.len() as i64;
            let (digest, bytes) = with_digest(bytes).await?;
            let _guard = service.blobs.lock().await;
            let attached = async {
                service.store_blob(&digest, bytes).await?;
                service
                    .insert_attachment(target, &filename, &mime_type, &digest, size)
                    .await
            }
            .await;
            if attached.is_err() {
                service.release_blobs(vec![digest]).await;
            }
            // `put` has consumed the bytes by now.
            drop(hold);
            attached
        })
        .await
    }

    /// Fails with [`ServiceError::NotFound`] unless the item or location exists.
    pub async fn require_target(&self, target: AttachmentTarget) -> ServiceResult<()> {
        let mut conn = self.pool.acquire().await?;
        require(&mut conn, entity_of(target), target.entity_id()).await
    }

    pub async fn get_attachment(&self, id: AttachmentId) -> ServiceResult<Attachment> {
        fetch_attachment(&mut *self.pool.acquire().await?, id).await
    }

    /// The attachments of one item or location, oldest first.
    pub async fn list_attachments(
        &self,
        target: AttachmentTarget,
        page: PageRequest,
    ) -> ServiceResult<Page<Attachment>> {
        // One snapshot for all reads, so a deleted target can't look like an empty one.
        let mut tx = self.pool.begin().await?;
        require(&mut tx, entity_of(target), target.entity_id()).await?;
        let total = sqlx::query_scalar(
            "SELECT COUNT(*) FROM attachments WHERE entity_type = ? AND entity_id = ?",
        )
        .bind(target.entity_type().as_str())
        .bind(target.entity_id())
        .fetch_one(&mut *tx)
        .await?;
        let rows = sqlx::query(select_attachments!(
            "WHERE entity_type = ? AND entity_id = ? ORDER BY id LIMIT ? OFFSET ?"
        ))
        .bind(target.entity_type().as_str())
        .bind(target.entity_id())
        .bind(page.limit())
        .bind(page.offset())
        .fetch_all(&mut *tx)
        .await?;
        let attachments = rows
            .iter()
            .map(attachment_from_row)
            .collect::<Result<_, _>>()?;
        Ok(page.answer(attachments, total))
    }

    /// The content of one attachment.
    pub async fn read_attachment(&self, id: AttachmentId) -> ServiceResult<Vec<u8>> {
        let (_, mut file) = self.open_attachment(id).await?;
        let mut content = Vec::new();
        file.read_to_end(&mut content).await?;
        Ok(content)
    }

    /// One attachment with its file opened for reading, so deleting it meanwhile doesn't cut the
    /// read short.
    pub async fn open_attachment(
        &self,
        id: AttachmentId,
    ) -> ServiceResult<(Attachment, tokio::fs::File)> {
        let attachment = self.get_attachment(id).await?;
        match self.blobs.open_blob(&attachment.sha256).await {
            Err(err) if err.kind() == ErrorKind::NotFound => {
                // Deleted since the first look: report that, not a storage failure.
                self.get_attachment(id).await?;
                Err(err.into())
            }
            file => Ok((attachment, file?)),
        }
    }

    /// Resolves an image attachment and its canonical inline image media type, rejecting
    /// non-image attachments with [`ServiceError::NotAnImage`].
    pub async fn thumbnail_target(
        &self,
        id: AttachmentId,
    ) -> ServiceResult<(Attachment, &'static str)> {
        let attachment = self.get_attachment(id).await?;
        let mime =
            inline_image_mime(attachment.mime_type.as_str()).ok_or(ServiceError::NotAnImage)?;
        Ok((attachment, mime))
    }

    /// Opens (generating and caching on disk as needed) a thumbnail for an already-resolved image
    /// attachment.
    pub async fn open_thumbnail_for(
        &self,
        attachment: &Attachment,
        original_mime: &'static str,
        size: ThumbnailSize,
    ) -> ServiceResult<Thumbnail> {
        match self
            .thumbnails
            .open(&self.blobs, &attachment.sha256, original_mime, size)
            .await
        {
            Ok(thumbnail) => Ok(thumbnail),
            Err(ThumbnailError::Busy) => Err(ServiceError::ThumbnailsBusy),
            Err(ThumbnailError::Io(err)) if err.kind() == ErrorKind::NotFound => {
                // Deleted since the first look: report that, not a storage failure.
                self.get_attachment(attachment.id).await?;
                Err(err.into())
            }
            Err(ThumbnailError::Io(err)) => Err(err.into()),
        }
    }

    /// Removes the attachment, and its file once nothing else has the same content.
    pub async fn delete_attachment(&self, id: AttachmentId) -> ServiceResult<()> {
        let service = self.clone();
        run_to_completion(async move {
            let _guard = service.blobs.lock().await;
            let mut tx = service.begin_write().await?;
            let attachment = fetch_attachment(&mut tx, id).await?;
            sqlx::query("DELETE FROM attachments WHERE id = ?")
                .bind(id.0)
                .execute(&mut *tx)
                .await?;
            mark_pending(&mut tx, &attachment.sha256).await?;
            tx.commit().await?;
            service.release_blobs(vec![attachment.sha256]).await;
            Ok(())
        })
        .await
    }

    /// Writes the file, replacing one that is there, which may be damaged. A new one is listed as
    /// pending first, so that an interrupted upload can't leave a file this database does not know
    /// about. The caller holds the blob lock.
    async fn store_blob(&self, digest: &Sha256Digest, bytes: Vec<u8>) -> ServiceResult<()> {
        if !self.blobs.exists(digest).await? {
            let mut tx = self.begin_write().await?;
            mark_pending(&mut tx, digest).await?;
            tx.commit().await?;
        }
        Ok(self.blobs.put(digest, bytes).await?)
    }

    /// Removes what an interrupted run left behind: pending files no attachment refers to, and
    /// temporary files. Every other file stays, since another database may own it. Warns of files
    /// this database does not know, and of those its attachments name that are not there.
    pub async fn sweep_attachments(&self) -> ServiceResult<()> {
        let _guard = self.blobs.lock().await;
        self.release_pending().await?;
        let known: HashSet<String> = sqlx::query_scalar(
            "SELECT sha256 FROM attachments UNION SELECT sha256 FROM pending_blobs",
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .collect();
        let (blobs, temporaries) = self.blobs.scan().await?;
        let unknown = blobs
            .iter()
            .filter(|digest| !known.contains(digest.as_str()))
            .count();
        if unknown > 0 {
            tracing::warn!(
                files = unknown,
                "the attachments directory holds files this database does not know; \
                 is it the right database? They were left alone"
            );
        }
        let named: Vec<String> = sqlx::query_scalar("SELECT DISTINCT sha256 FROM attachments")
            .fetch_all(&self.pool)
            .await?;
        let named = named
            .iter()
            .filter_map(|sha256| Sha256Digest::parse(sha256).ok())
            .collect();
        match self.blobs.missing(named).await {
            Ok(missing) if missing.is_empty() => {}
            Ok(missing) => tracing::warn!(
                files = missing.len(),
                "files of attachments are missing from the attachments directory; \
                 is it the right one?"
            ),
            Err(error) => tracing::warn!(%error, "failed to look for the files of attachments"),
        }
        for path in temporaries {
            if let Err(error) = self.blobs.remove_path(path.clone()).await {
                tracing::warn!(%error, path = %path.display(), "failed to remove temporary file");
            }
        }
        Ok(())
    }

    async fn insert_attachment(
        &self,
        target: AttachmentTarget,
        filename: &Filename,
        mime_type: &MimeType,
        digest: &Sha256Digest,
        size: i64,
    ) -> ServiceResult<Attachment> {
        let mut tx = self.begin_write().await?;
        require(&mut tx, entity_of(target), target.entity_id()).await?;
        let id = sqlx::query(
            "INSERT INTO attachments \
             (entity_type, entity_id, filename, mime_type, sha256, size_bytes) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(target.entity_type().as_str())
        .bind(target.entity_id())
        .bind(filename.as_str())
        .bind(mime_type.as_str())
        .bind(digest.as_str())
        .bind(size)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        let attachment = fetch_attachment(&mut tx, AttachmentId(id)).await?;
        clear_pending(&mut tx, digest).await?;
        tx.commit().await?;
        Ok(attachment)
    }

    /// Releases every pending file. The caller holds the blob lock.
    pub(super) async fn release_pending(&self) -> ServiceResult<()> {
        let pending = sqlx::query("SELECT sha256 FROM pending_blobs")
            .fetch_all(&self.pool)
            .await?;
        let pending = pending
            .iter()
            .map(digest_from_row)
            .collect::<Result<_, _>>()?;
        self.release_blobs(pending).await;
        Ok(())
    }

    /// Removes the pending files no row refers to. A file that is not pending stays, since another
    /// database may own it. While files are kept, unused ones stay pending. The caller holds the
    /// blob lock.
    pub(super) async fn release_blobs(&self, digests: Vec<Sha256Digest>) {
        for digest in digests {
            // The rows are already settled, so a leftover file is logged rather than reported.
            if let Err(error) = self.release_blob(&digest).await {
                tracing::warn!(%error, sha256 = digest.as_str(), "failed to remove unused blob");
            }
        }
    }

    async fn release_blob(&self, digest: &Sha256Digest) -> ServiceResult<()> {
        let used: Option<bool> = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM attachments WHERE sha256 = p.sha256) \
             FROM pending_blobs p WHERE p.sha256 = ?",
        )
        .bind(digest.as_str())
        .fetch_optional(&self.pool)
        .await?;
        let Some(used) = used else {
            return Ok(());
        };
        if !used {
            if self.blobs.keeps_files() {
                return Ok(());
            }
            self.blobs.remove(digest).await?;
        }
        clear_pending(&mut *self.pool.acquire().await?, digest).await?;
        Ok(())
    }
}

pub(super) async fn mark_pending(
    conn: &mut SqliteConnection,
    digest: &Sha256Digest,
) -> ServiceResult<()> {
    sqlx::query("INSERT OR IGNORE INTO pending_blobs (sha256) VALUES (?)")
        .bind(digest.as_str())
        .execute(conn)
        .await?;
    Ok(())
}

async fn clear_pending(conn: &mut SqliteConnection, digest: &Sha256Digest) -> ServiceResult<()> {
    sqlx::query("DELETE FROM pending_blobs WHERE sha256 = ?")
        .bind(digest.as_str())
        .execute(conn)
        .await?;
    Ok(())
}

/// Runs on its own task, so a caller that stops waiting can't leave files and rows out of step.
pub(super) async fn run_to_completion<T: Send + 'static>(
    operation: impl Future<Output = ServiceResult<T>> + Send + 'static,
) -> ServiceResult<T> {
    tokio::spawn(operation)
        .await
        .map_err(std::io::Error::from)?
}

/// Deletes the rows, lists their files as pending and returns the digests, for release after the
/// commit.
pub(super) async fn delete_attachment_rows(
    conn: &mut SqliteConnection,
    target: AttachmentTarget,
) -> ServiceResult<Vec<Sha256Digest>> {
    let rows = sqlx::query(
        "DELETE FROM attachments WHERE entity_type = ? AND entity_id = ? RETURNING sha256",
    )
    .bind(target.entity_type().as_str())
    .bind(target.entity_id())
    .fetch_all(&mut *conn)
    .await?;
    let digests: Vec<Sha256Digest> = rows.iter().map(digest_from_row).collect::<Result<_, _>>()?;
    for digest in &digests {
        mark_pending(conn, digest).await?;
    }
    Ok(digests)
}

fn entity_of(target: AttachmentTarget) -> Entity {
    match target {
        AttachmentTarget::Item(_) => Entity::Item,
        AttachmentTarget::Location(_) => Entity::Location,
    }
}

async fn fetch_attachment(
    conn: &mut SqliteConnection,
    id: AttachmentId,
) -> ServiceResult<Attachment> {
    let row = sqlx::query(select_attachments!("WHERE id = ?"))
        .bind(id.0)
        .fetch_optional(conn)
        .await?
        .ok_or(ServiceError::not_found(Entity::Attachment, id.0))?;
    Ok(attachment_from_row(&row)?)
}

fn digest_from_row(row: &SqliteRow) -> Result<Sha256Digest, sqlx::Error> {
    Sha256Digest::parse(row.try_get("sha256")?).map_err(|err| sqlx::Error::Decode(Box::new(err)))
}

pub(super) fn attachment_from_row(row: &SqliteRow) -> Result<Attachment, sqlx::Error> {
    let decode = |err| sqlx::Error::Decode(Box::new(err));
    let entity_id = row.try_get("entity_id")?;
    Ok(Attachment {
        id: AttachmentId(row.try_get("id")?),
        target: match row.try_get("entity_type")? {
            "item" => AttachmentTarget::Item(ItemId(entity_id)),
            "location" => AttachmentTarget::Location(LocationId(entity_id)),
            other => return Err(sqlx::Error::Decode(other.into())),
        },
        filename: Filename::parse(row.try_get("filename")?).map_err(decode)?,
        mime_type: MimeType::parse(row.try_get("mime_type")?).map_err(decode)?,
        sha256: digest_from_row(row)?,
        size_bytes: row.try_get("size_bytes")?,
        created_at: row.try_get("created_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[tokio::test]
    async fn a_sweep_removes_the_file_of_an_upload_that_never_got_its_row() {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool, dir.path()).unwrap();
        let (digest, bytes) = with_digest(b"abc".to_vec()).await.unwrap();
        // As far as an upload gets before a crash.
        service.store_blob(&digest, bytes).await.unwrap();
        assert!(service.blobs.exists(&digest).await.unwrap());

        service.sweep_attachments().await.unwrap();

        assert!(!service.blobs.exists(&digest).await.unwrap());
    }
}
