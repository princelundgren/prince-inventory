use std::future::Future;
use std::io::ErrorKind;

use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, Filename, ItemId, LocationId, MimeType, Page,
    PageRequest, Sha256Digest,
};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::{Entity, Service, ServiceError, ServiceResult, require};
use crate::blob::with_digest;

macro_rules! select_attachments {
    ($tail:literal) => {
        concat!(
            "SELECT id, entity_type, entity_id, filename, mime_type, sha256, size_bytes, ",
            "created_at FROM attachments ",
            $tail
        )
    };
}

impl Service {
    /// Stores the file, once per distinct content, and links it to the target.
    pub async fn attach(
        &self,
        target: AttachmentTarget,
        filename: &str,
        mime_type: &str,
        bytes: Vec<u8>,
    ) -> ServiceResult<Attachment> {
        let filename = Filename::parse(filename)?;
        let mime_type = MimeType::parse(mime_type)?;
        let service = self.clone();
        run_to_completion(async move {
            let size = bytes.len() as i64;
            let (digest, bytes) = with_digest(bytes).await?;
            let _guard = service.blobs.lock().await;
            let attached = async {
                service.blobs.put(&digest, bytes).await?;
                service
                    .insert_attachment(target, &filename, &mime_type, &digest, size)
                    .await
            }
            .await;
            if attached.is_err() {
                service.release_blobs(vec![digest]).await;
            }
            attached
        })
        .await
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
        let attachment = self.get_attachment(id).await?;
        match self.blobs.read(&attachment.sha256).await {
            Err(err) if err.kind() == ErrorKind::NotFound => {
                // Deleted since the first look: report that, not a storage failure.
                self.get_attachment(id).await?;
                Err(err.into())
            }
            content => Ok(content?),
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
            tx.commit().await?;
            service.release_blobs(vec![attachment.sha256]).await;
            Ok(())
        })
        .await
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
        tx.commit().await?;
        Ok(attachment)
    }

    /// Removes the files no row refers to. The caller holds the blob lock.
    pub(super) async fn release_blobs(&self, digests: Vec<Sha256Digest>) {
        for digest in digests {
            // The rows are already settled, so a leftover file is logged rather than reported.
            if let Err(error) = self.release_blob(&digest).await {
                tracing::warn!(%error, sha256 = digest.as_str(), "failed to remove unused blob");
            }
        }
    }

    async fn release_blob(&self, digest: &Sha256Digest) -> ServiceResult<()> {
        let used = sqlx::query("SELECT 1 FROM attachments WHERE sha256 = ? LIMIT 1")
            .bind(digest.as_str())
            .fetch_optional(&self.pool)
            .await?;
        if used.is_none() {
            self.blobs.remove(digest).await?;
        }
        Ok(())
    }
}

/// Runs on its own task, so a caller that stops waiting can't leave files and rows out of step.
pub(super) async fn run_to_completion<T: Send + 'static>(
    operation: impl Future<Output = ServiceResult<T>> + Send + 'static,
) -> ServiceResult<T> {
    tokio::spawn(operation)
        .await
        .map_err(std::io::Error::from)?
}

/// Deletes the rows and returns their digests, for release after the commit.
pub(super) async fn delete_attachment_rows(
    conn: &mut SqliteConnection,
    target: AttachmentTarget,
) -> ServiceResult<Vec<Sha256Digest>> {
    let rows = sqlx::query(
        "DELETE FROM attachments WHERE entity_type = ? AND entity_id = ? RETURNING sha256",
    )
    .bind(target.entity_type().as_str())
    .bind(target.entity_id())
    .fetch_all(conn)
    .await?;
    Ok(rows.iter().map(digest_from_row).collect::<Result<_, _>>()?)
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

fn attachment_from_row(row: &SqliteRow) -> Result<Attachment, sqlx::Error> {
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
