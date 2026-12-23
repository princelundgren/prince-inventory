use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, Filename, MimeType, Page, PageRequest,
};
use reqwest::header;

use crate::{ClientError, InventoryClient};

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
        Ok(self.send_untimed(request).await?.json().await?)
    }

    pub async fn get_attachment(&self, id: AttachmentId) -> Result<Attachment, ClientError> {
        let url = self.url(&format!("attachments/{}", id.0));
        self.json(self.http.get(url)).await
    }

    /// The content of the attachment. No request timeout applies, however long it takes.
    pub async fn download_attachment(&self, id: AttachmentId) -> Result<Vec<u8>, ClientError> {
        let url = self.url(&format!("attachments/{}/content", id.0));
        let response = self.send_untimed(self.http.get(url)).await?;
        Ok(response.bytes().await?.into())
    }

    pub async fn delete_attachment(&self, id: AttachmentId) -> Result<(), ClientError> {
        let url = self.url(&format!("attachments/{}", id.0));
        self.send(self.http.delete(url)).await?;
        Ok(())
    }
}

fn attachments_of(target: AttachmentTarget) -> String {
    let collection = match target {
        AttachmentTarget::Item(_) => "items",
        AttachmentTarget::Location(_) => "locations",
    };
    format!("{collection}/{}/attachments", target.entity_id())
}
