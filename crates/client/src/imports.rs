use prince_inventory_core::HomeboxImport;
use reqwest::{RequestBuilder, StatusCode, header};
use tokio::fs::File;

use crate::{ClientError, InventoryClient, refusal};

/// The media type of an exported archive.
pub const ARCHIVE_TYPE: &str = "application/gzip";
/// The media type of a Homebox file.
pub const HOMEBOX_TYPE: &str = "text/csv";

impl InventoryClient {
    /// Restores an exported archive of `size_bytes` into an inventory that is empty. No request
    /// timeout applies, however long it takes.
    pub async fn restore_archive(&self, archive: File, size_bytes: u64) -> Result<(), ClientError> {
        let request = self.http.put(self.url("import/archive"));
        let request = with_file(request, ARCHIVE_TYPE, archive, size_bytes);
        let response = self.send_untimed(request).await?;
        // Anything else, as a page of a proxy, does not say that the archive was restored.
        if response.status() != StatusCode::NO_CONTENT {
            return Err(refusal(response, self.request_timeout).await);
        }
        Ok(())
    }

    /// Adds the items of a Homebox CSV file of `size_bytes`, and with `create_fields` a field for
    /// each column that has none. No request timeout applies, however long it takes.
    pub async fn import_homebox(
        &self,
        file: File,
        size_bytes: u64,
        create_fields: bool,
    ) -> Result<HomeboxImport, ClientError> {
        let request = self.http.post(self.url("import/homebox"));
        let request = request.query(&[("create_fields", create_fields)]);
        let request = with_file(request, HOMEBOX_TYPE, file, size_bytes);
        self.parsed(self.send_untimed(request).await?).await
    }
}

/// The request with the file as its body. Its size goes first, so that the server can refuse a
/// file that is too large before it is sent.
fn with_file(
    request: RequestBuilder,
    media_type: &str,
    file: File,
    size_bytes: u64,
) -> RequestBuilder {
    request
        .header(header::CONTENT_TYPE, media_type)
        .header(header::CONTENT_LENGTH, size_bytes)
        .body(file)
}
