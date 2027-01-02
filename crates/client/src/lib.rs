mod attachments;
mod comments;
mod exports;
mod fields;
mod imports;
mod items;
mod locations;
mod pictures;

use std::time::Duration;

use prince_inventory_core::{HealthStatus, PageRequest, ProblemDetails};
use reqwest::{RequestBuilder, Response, header};
use serde::de::DeserializeOwned;
use thiserror::Error;
use url::{Host, Url};

pub use exports::{Export, ExportFormat};
pub use imports::{ARCHIVE_TYPE, HOMEBOX_TYPE};

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;
/// Room for a page of the largest items, about 32 MiB, and for a tree of tens of thousands of
/// locations.
const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error(
        "invalid base URL '{0}': expected http:// or https:// URL without credentials, query, or fragment"
    )]
    InvalidBaseUrl(String),
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    /// A successful answer that is not the JSON the API gives. The message leaves out the cause,
    /// which can quote the answer at any length.
    #[error("the answer is not what the API gives (line {}, column {})", .0.line(), .0.column())]
    InvalidJson(#[from] serde_json::Error),
    /// A successful answer over the size allowed for it. The rest of it was not read.
    #[error("the answer is larger than the {limit} bytes allowed for it")]
    TooLarge { limit: u64 },
    /// A successful answer of another type than the one asked for, as from a proxy.
    #[error("the answer is not {expected}")]
    UnexpectedType { expected: &'static str },
    /// A successful answer that ends where the connection does, as from an old proxy.
    #[error("the answer does not say where it ends, so it could be cut short unnoticed")]
    UnknownEnd,
    /// A successful answer that began and then stalled, so what it says is not known.
    #[error("the rest of the answer did not arrive in time")]
    Stalled,
    /// The server refused the request and said why.
    #[error("{} (HTTP {status}): {}", problem.title, problem.detail)]
    Problem {
        status: u16,
        problem: ProblemDetails,
    },
    /// An error answer without a problem document, as from a proxy.
    #[error("unexpected HTTP status {status}: {body}")]
    UnexpectedStatus { status: u16, body: String },
}

#[derive(Clone)]
pub struct InventoryClient {
    base_url: String,
    token: Option<String>,
    http: reqwest::Client,
    /// For every request but a file transfer
    request_timeout: Duration,
    max_json_bytes: u64,
}

impl std::fmt::Debug for InventoryClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InventoryClient")
            .field("base_url", &self.base_url)
            .field("token", &self.token.as_ref().map(|_| "[REDACTED]"))
            .finish_non_exhaustive()
    }
}

impl InventoryClient {
    /// A client for the server at `base_url`. It uses the proxy the environment names, but never
    /// for `localhost`, a name under `.localhost`, or a loopback or unspecified address (`0.0.0.0`,
    /// `::`).
    pub fn new(base_url: impl AsRef<str>, token: Option<String>) -> Result<Self, ClientError> {
        let url = parse_base_url(base_url.as_ref())?;
        let mut http = reqwest::Client::builder()
            .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
            // Following one can turn a write into a read that succeeds, or send a file elsewhere.
            .redirect(reqwest::redirect::Policy::none());
        if names_this_machine(&url) {
            // reqwest takes the proxy from the environment for these too, and it would get the token.
            http = http.no_proxy();
        }
        Ok(Self {
            base_url: url.as_str().trim_end_matches('/').to_owned(),
            token,
            http: http.build()?,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            max_json_bytes: MAX_JSON_BYTES,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The server's health, also when it answers `503` because it is not healthy. A `503`
    /// without a health report, as from a proxy, is a [`ClientError::UnexpectedStatus`].
    pub async fn health(&self) -> Result<HealthStatus, ClientError> {
        match self.json(self.http.get(self.url("health"))).await {
            Err(ClientError::UnexpectedStatus { status: 503, body }) => serde_json::from_str(&body)
                .map_err(|_| ClientError::UnexpectedStatus { status: 503, body }),
            answer => answer,
        }
    }

    /// The URL of an API path, given without its leading slash.
    fn url(&self, path: &str) -> String {
        format!("{}/api/v1/{path}", self.base_url)
    }

    fn page(&self, path: &str, page: PageRequest) -> RequestBuilder {
        let range = [("limit", page.limit()), ("offset", page.offset())];
        self.http.get(self.url(path)).query(&range)
    }

    async fn json<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, ClientError> {
        self.parsed(self.send(request).await?).await
    }

    async fn parsed<T: DeserializeOwned>(&self, response: Response) -> Result<T, ClientError> {
        // A transfer has no timeout of its own, and what it answers is short.
        let body = body_within(response, self.max_json_bytes);
        let body = tokio::time::timeout(self.request_timeout, body)
            .await
            .map_err(|_| ClientError::Stalled)??;
        Ok(serde_json::from_slice(&body)?)
    }

    /// The answer to the request, if it is a success and arrives in time.
    async fn send(&self, request: RequestBuilder) -> Result<Response, ClientError> {
        self.send_untimed(request.timeout(self.request_timeout))
            .await
    }

    async fn send_untimed(&self, request: RequestBuilder) -> Result<Response, ClientError> {
        let response = self.apply_auth(request).send().await?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(refusal(response, self.request_timeout).await)
    }

    fn apply_auth(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.token {
            Some(token) => req.bearer_auth(token),
            None => req,
        }
    }
}

/// The whole answer, or an error as soon as it turns out to be larger than `limit` bytes.
async fn body_within(mut response: Response, limit: u64) -> Result<Vec<u8>, ClientError> {
    if response.content_length().is_some_and(|size| size > limit) {
        return Err(ClientError::TooLarge { limit });
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if (body.len() + chunk.len()) as u64 > limit {
            return Err(ClientError::TooLarge { limit });
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The media type of the answer, without its parameters.
fn media_type(response: &Response) -> Option<&str> {
    let content_type = response.headers().get(header::CONTENT_TYPE)?;
    Some(content_type.to_str().ok()?.split(';').next()?.trim())
}

async fn refusal(response: Response, body_timeout: Duration) -> ClientError {
    let status = response.status().as_u16();
    let is_problem = media_type(&response)
        .is_some_and(|sent| sent.eq_ignore_ascii_case("application/problem+json"));
    // A transfer has no timeout of its own, and its refusal must not stall the caller.
    let body = tokio::time::timeout(body_timeout, error_body(response))
        .await
        .unwrap_or_default();
    if is_problem && let Ok(problem) = serde_json::from_str(&body) {
        return ClientError::Problem { status, problem };
    }
    ClientError::UnexpectedStatus { status, body }
}

/// The start of an error answer: who answers is not to be trusted with the client's memory.
async fn error_body(mut response: Response) -> String {
    let mut body = Vec::new();
    while body.len() < MAX_ERROR_BODY_BYTES
        && let Ok(Some(chunk)) = response.chunk().await
    {
        let take = (MAX_ERROR_BODY_BYTES - body.len()).min(chunk.len());
        body.extend_from_slice(&chunk[..take]);
    }
    String::from_utf8_lossy(&body).into_owned()
}

fn redact_raw_url(raw: &str) -> String {
    let trimmed = raw.trim();
    // Without a scheme it may be a token put in the wrong place.
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return "[REDACTED]".to_owned();
    };
    let authority_and_rest = rest.trim_start_matches(['/', '\\']);
    let slashes = &rest[..rest.len() - authority_and_rest.len()];
    let authority_end = authority_and_rest
        .find(['/', '\\', '?', '#'])
        .unwrap_or(authority_and_rest.len());
    let (authority, rest) = authority_and_rest.split_at(authority_end);
    if let Some((_, host)) = authority.rsplit_once('@') {
        format!("{scheme}://{slashes}[REDACTED]@{host}{rest}")
    } else {
        trimmed.to_owned()
    }
}

fn parse_base_url(raw: &str) -> Result<Url, ClientError> {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(ClientError::InvalidBaseUrl(redact_raw_url(raw)));
    };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || rest.starts_with(['/', '\\'])
    {
        return Err(ClientError::InvalidBaseUrl(redact_raw_url(raw)));
    }
    let parsed =
        Url::parse(trimmed).map_err(|_| ClientError::InvalidBaseUrl(redact_raw_url(raw)))?;
    let has_credentials = !parsed.username().is_empty() || parsed.password().is_some();
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || has_credentials
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ClientError::InvalidBaseUrl(redact_raw_url(raw)));
    }
    Ok(parsed)
}

fn names_this_machine(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.strip_suffix('.').unwrap_or(name);
            name == "localhost" || name.ends_with(".localhost")
        }
        Some(Host::Ipv4(address)) => address.is_loopback() || address.is_unspecified(),
        Some(Host::Ipv6(address)) => {
            let address = address.to_canonical();
            address.is_loopback() || address.is_unspecified()
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use prince_inventory_core::{
        Attachment, AttachmentId, AttachmentTarget, Filename, Item, ItemId, LabelCode, LocationId,
        LocationNode, MAX_DESCRIPTION_LEN, MAX_EXTRA_BYTES, MAX_NAME_LEN, MAX_ORDERED_PICTURES,
        MAX_PAGE_LIMIT, MAX_PICTURE_ID_LEN, MimeType, PictureId, Quantity,
    };

    use super::*;

    #[test]
    fn normalizes_trailing_slashes() {
        let client = InventoryClient::new("https://inventory.example.com///", None).unwrap();
        assert_eq!(client.base_url(), "https://inventory.example.com");

        let local = InventoryClient::new("  HTTP://127.0.0.1:8080/ ", None).unwrap();
        assert_eq!(local.base_url(), "http://127.0.0.1:8080");
    }

    #[test]
    fn rejects_invalid_base_urls() {
        for bad in [
            "",
            "localhost:8080",
            "ftp://example.com",
            "http://",
            "https:///path",
            "http://\\path",
            "http://user:secret@127.0.0.1:8080",
            "http://example.com?a=1",
            "http://example.com#frag",
            "http://not a host",
            "http://example.com:abc",
        ] {
            assert!(
                matches!(
                    InventoryClient::new(bad, None),
                    Err(ClientError::InvalidBaseUrl(_))
                ),
                "expected InvalidBaseUrl for '{bad}'"
            );
        }
    }

    #[test]
    fn tells_urls_that_name_this_machine_from_others() {
        for (url, this_machine) in [
            ("http://127.0.0.1:8080", true),
            ("http://127.1.2.3", true),
            ("http://[::1]:8080", true),
            ("http://[::ffff:127.0.0.1]", true),
            ("http://0.0.0.0:8080", true),
            ("http://[::]:8080", true),
            ("https://LOCALHOST", true),
            ("http://localhost.", true),
            ("http://inventory.localhost", true),
            ("http://192.168.1.2", false),
            ("http://[fe80::1]", false),
            ("http://localhost.example.com", false),
            ("http://notlocalhost", false),
            ("http://127.0.0.1.example.com", false),
        ] {
            assert_eq!(
                names_this_machine(&parse_base_url(url).unwrap()),
                this_machine,
                "{url}"
            );
        }
    }

    /// Answers every connection with `body`, after `delay`.
    fn slow_server(delay: Duration, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                let mut connection = connection.unwrap();
                let _ = connection.read(&mut [0; 4096]);
                std::thread::sleep(delay);
                let _ = write!(
                    connection,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        url
    }

    /// Answers one request with `status` and `body`.
    fn answering(status: &'static str, content_type: &'static str, body: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let _ = connection.read(&mut [0; 4096]);
            let _ = write!(
                connection,
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
        });
        url
    }

    /// The record of attachment 1, a file of `size_bytes`.
    fn record(size_bytes: i64) -> Attachment {
        serde_json::from_value(serde_json::json!({
            "id": 1, "entity_type": "item", "entity_id": 1, "filename": "a",
            "mime_type": "text/plain", "sha256": "0".repeat(64), "size_bytes": size_bytes,
            "created_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap()
    }

    /// Answers one request with `answer` and keeps the connection open, as if more were to come.
    fn unfinished(answer: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let _ = connection.read(&mut [0; 4096]);
            connection.write_all(answer.as_bytes()).unwrap();
            std::thread::sleep(Duration::from_secs(60));
        });
        url
    }

    /// Answers that go over 8 bytes, with and without saying so in advance.
    fn over_eight_bytes() -> [String; 2] {
        [
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n     \r\n4\r\n    \r\n"
                .to_owned(),
        ]
    }

    #[tokio::test]
    async fn a_json_answer_over_the_limit_is_refused_without_the_rest() {
        for answer in over_eight_bytes() {
            let mut client = InventoryClient::new(unfinished(answer.clone()), None).unwrap();
            client.max_json_bytes = 8;

            let refused = tokio::time::timeout(Duration::from_secs(5), client.location_tree());

            let error = refused.await.expect("no wait for the rest").unwrap_err();
            assert!(
                matches!(error, ClientError::TooLarge { limit: 8 }),
                "{answer:?}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn a_download_stops_once_it_is_larger_than_its_record() {
        for answer in over_eight_bytes() {
            let client = InventoryClient::new(unfinished(answer.clone()), None).unwrap();

            let file = record(8);
            let refused =
                tokio::time::timeout(Duration::from_secs(5), client.download_attachment(&file));

            let error = refused.await.expect("no wait for the rest").unwrap_err();
            assert!(
                matches!(error, ClientError::TooLarge { limit: 8 }),
                "{answer:?}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn an_answer_of_exactly_the_limit_is_read() {
        let url = answering("200 OK", "application/json", "[      ]");
        let mut client = InventoryClient::new(url, None).unwrap();
        client.max_json_bytes = 8;

        assert_eq!(client.location_tree().await.unwrap(), []);
    }

    #[tokio::test]
    async fn an_answer_that_is_not_what_the_api_gives_is_not_quoted() {
        let url = answering("200 OK", "application/json", r#""a long text""#);

        let error = InventoryClient::new(url, None)
            .unwrap()
            .location_tree()
            .await
            .unwrap_err();

        assert!(matches!(error, ClientError::InvalidJson(_)), "{error}");
        assert!(!error.to_string().contains("long"), "{error}");
    }

    #[test]
    fn the_limit_leaves_room_for_the_largest_answers() {
        // JSON writes U+0001 in six bytes, the most any character takes.
        let widest = |chars: usize| "\u{1}".repeat(chars);
        let item = Item {
            id: ItemId(i64::MAX),
            code: Some(LabelCode::from_random([0; 10])),
            name: widest(MAX_NAME_LEN),
            description: widest(MAX_DESCRIPTION_LEN),
            quantity: Quantity::new(i64::MAX).unwrap(),
            location_id: Some(LocationId(i64::MAX)),
            extra: serde_json::Map::new(),
            archived: false,
            picture: Some(PictureId::parse(&"a".repeat(MAX_PICTURE_ID_LEN)).unwrap()),
            image_ids: vec![AttachmentId(i64::MAX); MAX_ORDERED_PICTURES],
            primary_image_id: Some(AttachmentId(i64::MAX)),
            created_at: "2026-01-01T00:00:00.000Z".to_owned(),
            updated_at: "2026-01-01T00:00:00.000Z".to_owned(),
        };
        let location = LocationNode {
            id: LocationId(i64::MAX),
            name: widest(MAX_NAME_LEN),
            children: Vec::new(),
        };
        let size = |json: String| json.len() as u64;

        let largest_item = size(serde_json::to_string(&item).unwrap()) + MAX_EXTRA_BYTES as u64;
        let largest_node = size(serde_json::to_string(&location).unwrap());

        assert!((largest_item + 1) * MAX_PAGE_LIMIT as u64 + 1024 < MAX_JSON_BYTES);
        assert!((largest_node + 1) * 40_000 < MAX_JSON_BYTES);
    }

    #[tokio::test]
    async fn an_unhealthy_server_still_reports_its_health() {
        let report = r#"{"status":"unavailable","version":"1.2.3"}"#;
        let url = answering("503 Service Unavailable", "application/json", report);

        let health = InventoryClient::new(url, None).unwrap().health().await;

        let health = health.unwrap();
        assert_eq!(
            (health.status.as_str(), health.version.as_str()),
            ("unavailable", "1.2.3")
        );
    }

    #[tokio::test]
    async fn a_proxy_503_is_not_a_health_report() {
        let page = "<h1>Service Unavailable</h1>";
        let url = answering("503 Service Unavailable", "text/html", page);

        let health = InventoryClient::new(url, None).unwrap().health().await;

        assert!(matches!(
            health,
            Err(ClientError::UnexpectedStatus { status: 503, body }) if body == page
        ));
    }

    #[tokio::test]
    async fn file_transfers_outlast_the_request_timeout() {
        let answer: &'static str = serde_json::to_string(&record(1)).unwrap().leak();
        let url = slow_server(Duration::from_millis(300), answer);
        let mut client = InventoryClient::new(url, None).unwrap();
        client.request_timeout = Duration::from_millis(50);
        let target = AttachmentTarget::Item(ItemId(1));
        let name = Filename::parse("a").unwrap();
        let kind = MimeType::parse("text/plain").unwrap();

        let timed = client.get_attachment(AttachmentId(1)).await;
        let uploaded = client.upload_attachment(target, &name, &kind, b"a".to_vec());
        let file = record(answer.len() as i64);
        let downloaded = client.download_attachment(&file);
        let thumb = client.thumbnail(
            AttachmentId(1),
            prince_inventory_core::ThumbnailSize::Sm,
            answer.len() as u64,
        );
        let exported = client.export(ExportFormat::Csv);
        let empty = || tokio::fs::File::from_std(tempfile::tempfile().unwrap());
        let restored = client.restore_archive(empty(), 0);
        let imported = client.import_homebox(empty(), 0, false);

        assert!(matches!(timed, Err(ClientError::Http(error)) if error.is_timeout()));
        assert_eq!(uploaded.await.unwrap().id, AttachmentId(1));
        assert_eq!(downloaded.await.unwrap(), answer.as_bytes());
        assert_eq!(thumb.await.unwrap().0, answer.as_bytes());
        assert!(exported.await.unwrap().chunk().await.unwrap().is_some());
        // These two are answered as well, though not with what they expect.
        assert!(matches!(
            restored.await,
            Err(ClientError::UnexpectedStatus { status: 200, .. })
        ));
        assert!(matches!(imported.await, Err(ClientError::InvalidJson(_))));
    }

    #[tokio::test]
    async fn a_thumbnail_stops_once_it_is_larger_than_allowed() {
        for answer in over_eight_bytes() {
            let client = InventoryClient::new(unfinished(answer.clone()), None).unwrap();
            let size = prince_inventory_core::ThumbnailSize::Sm;

            let refused = tokio::time::timeout(
                Duration::from_secs(5),
                client.thumbnail(AttachmentId(1), size, 8),
            );

            let error = refused.await.expect("no wait for the rest").unwrap_err();
            assert!(
                matches!(error, ClientError::TooLarge { limit: 8 }),
                "{answer:?}: {error}"
            );
        }
    }

    #[tokio::test]
    async fn a_stalled_error_body_does_not_stall_a_transfer() {
        let head = "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 9\r\n\r\n";
        let url = unfinished(head.to_owned());
        let mut client = InventoryClient::new(url, None).unwrap();
        client.request_timeout = Duration::from_millis(50);

        let file = record(9);
        let download = client.download_attachment(&file);
        let answered = tokio::time::timeout(Duration::from_secs(5), download).await;

        let error = answered.expect("an answer").unwrap_err();
        assert!(matches!(
            error,
            ClientError::UnexpectedStatus { status: 502, .. }
        ));
    }

    #[tokio::test]
    async fn a_stalled_answer_does_not_stall_an_import() {
        let head = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n";
        let mut client = InventoryClient::new(unfinished(head.to_owned()), None).unwrap();
        client.request_timeout = Duration::from_millis(50);

        let empty = tokio::fs::File::from_std(tempfile::tempfile().unwrap());
        let import = client.import_homebox(empty, 0, false);
        let answered = tokio::time::timeout(Duration::from_secs(5), import).await;

        let error = answered.expect("no wait for the rest").unwrap_err();
        assert!(matches!(error, ClientError::Stalled), "{error}");
    }

    #[test]
    fn debug_redacts_token() {
        let client = InventoryClient::new(
            "http://127.0.0.1:8080",
            Some("pinv_super_secret".to_owned()),
        )
        .unwrap();
        for bad_cred_url in [
            "http://user:secret@127.0.0.1:8080",
            "http://user:secret@127.0.0.1:abc",
            "http:///user:secret@127.0.0.1:8080",
            "http://\\user:secret@127.0.0.1:8080",
            "ftp://user:secret@127.0.0.1:8080",
            "user:secret@127.0.0.1:8080",
        ] {
            let err = InventoryClient::new(bad_cred_url, None).unwrap_err();
            let msg = err.to_string();
            assert!(!msg.contains("secret"), "leaked secret for {bad_cred_url}");
            assert!(
                msg.contains("[REDACTED]"),
                "missing [REDACTED] for {bad_cred_url}"
            );
        }

        let debug = format!("{client:?}");
        assert!(!debug.contains("pinv_super_secret"));
        assert!(debug.contains("[REDACTED]"));
    }
}
