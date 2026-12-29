use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, Filename, MimeType, Page, PageRequest,
    ThumbnailSize,
};
use reqwest::header;

use crate::{ClientError, InventoryClient, body_within, media_type};

impl InventoryClient {
    pub async fn list_attachments(
        &self,
        target: AttachmentTarget,
        page: PageRequest,
    ) -> Result<Page<Attachment>, ClientError> {
        self.json(self.page(&attachments_of(target), page)).await
    }

    /// Attaches the file to the target. No request timeout applies, however long it takes.
    pub async fn upload_attachment(
        &self,
        target: AttachmentTarget,
        filename: &Filename,
        mime_type: &MimeType,
        content: Vec<u8>,
    ) -> Result<Attachment, ClientError> {
        let request = self
            .http
            .post(self.url(&attachments_of(target)))
            .query(&[("filename", filename.as_str())])
            .header(header::CONTENT_TYPE, mime_type.as_str())
            .body(content);
        self.parsed(self.send_untimed(request).await?).await
    }

    pub async fn get_attachment(&self, id: AttachmentId) -> Result<Attachment, ClientError> {
        let url = self.url(&format!("attachments/{}", id.0));
        self.json(self.http.get(url)).await
    }

    /// The content of the attachment, or [`ClientError::TooLarge`] when it is larger than the
    /// record says. No request timeout applies, however long it takes.
    pub async fn download_attachment(
        &self,
        attachment: &Attachment,
    ) -> Result<Vec<u8>, ClientError> {
        let url = self.url(&format!("attachments/{}/content", attachment.id.0));
        let response = self.send_untimed(self.http.get(url)).await?;
        let size = u64::try_from(attachment.size_bytes).unwrap_or(0);
        body_within(response, size).await
    }

    pub async fn delete_attachment(&self, id: AttachmentId) -> Result<(), ClientError> {
        let url = self.url(&format!("attachments/{}", id.0));
        self.send(self.http.delete(url)).await?;
        Ok(())
    }

    /// Downloads a thumbnail for an image attachment (up to `max_bytes`, allowing for
    /// original-file fallbacks), returning its bytes and media type. No request timeout applies.
    pub async fn thumbnail(
        &self,
        id: AttachmentId,
        size: ThumbnailSize,
        max_bytes: u64,
    ) -> Result<(Vec<u8>, String), ClientError> {
        let url = self.url(&format!("attachments/{}/thumbnail", id.0));
        let request = self.http.get(url).query(&[("size", size.as_str())]);
        let response = self.send_untimed(request).await?;
        let content_type = media_type(&response)
            .unwrap_or("application/octet-stream")
            .to_owned();
        let bytes = body_within(response, max_bytes).await?;
        Ok((bytes, content_type))
    }
}

fn attachments_of(target: AttachmentTarget) -> String {
    let collection = match target {
        AttachmentTarget::Item(_) => "items",
        AttachmentTarget::Location(_) => "locations",
    };
    format!("{collection}/{}/attachments", target.entity_id())
}
