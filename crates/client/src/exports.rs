use reqwest::{Response, header};

use crate::{ARCHIVE_TYPE, ClientError, InventoryClient, media_type};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// Everything, to restore from
    Archive,
    /// The archive's `inventory.json` alone
    Json,
    /// One row for each item, for a spreadsheet and not to restore from
    Csv,
}

impl ExportFormat {
    fn name(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Json => "json",
            Self::Csv => "csv",
        }
    }

    fn media_type(self) -> &'static str {
        match self {
            Self::Archive => ARCHIVE_TYPE,
            Self::Json => "application/json",
            Self::Csv => "text/csv",
        }
    }
}

/// An export the server has written and is sending.
#[derive(Debug)]
pub struct Export(Response);

impl Export {
    /// The next part, or `None` once the whole export has arrived. An answer cut short is an error.
    pub async fn chunk(&mut self) -> Result<Option<impl AsRef<[u8]> + use<>>, ClientError> {
        Ok(self.0.chunk().await?)
    }
}

impl InventoryClient {
    /// Has the server write an export, and returns once it starts to send it. No request timeout
    /// applies, however long that and the sending take.
    pub async fn export(&self, format: ExportFormat) -> Result<Export, ClientError> {
        let request = self.http.post(self.url("export"));
        let request = request.query(&[("format", format.name())]);
        let response = self.send_untimed(request).await?;
        let expected = format.media_type();
        if media_type(&response).is_some_and(|sent| sent.eq_ignore_ascii_case(expected)) {
            return if says_its_end(&response) {
                Ok(Export(response))
            } else {
                Err(ClientError::UnknownEnd)
            };
        }
        Err(ClientError::UnexpectedType { expected })
    }
}

/// Whether a part that is missing at the end of the answer would be noticed.
fn says_its_end(response: &Response) -> bool {
    // Any other transfer coding than a last `chunked` ends where the connection does, also beside a
    // Content-Length, which then counts for nothing: `content_length` is `None`.
    response.content_length().is_some() || ends_with_chunked(response)
}

fn ends_with_chunked(response: &Response) -> bool {
    let codings = response.headers().get_all(header::TRANSFER_ENCODING);
    let last = codings.iter().next_back();
    last.and_then(|codings| codings.to_str().ok()?.rsplit(',').next())
        .is_some_and(|coding| coding.trim().eq_ignore_ascii_case("chunked"))
}
