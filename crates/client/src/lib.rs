mod fields;
mod items;
mod locations;

use std::time::Duration;

use prince_inventory_core::{HealthStatus, PageRequest, ProblemDetails};
use reqwest::{RequestBuilder, Response, header};
use serde::de::DeserializeOwned;
use thiserror::Error;

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error(
        "invalid base URL '{0}': expected http:// or https:// URL without credentials, query, or fragment"
    )]
    InvalidBaseUrl(String),
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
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
    pub fn new(base_url: impl AsRef<str>, token: Option<String>) -> Result<Self, ClientError> {
        let normalized = normalize_base_url(base_url.as_ref())?;
        let http = reqwest::Client::builder()
            .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
            .timeout(DEFAULT_REQUEST_TIMEOUT)
            .build()?;
        Ok(Self {
            base_url: normalized,
            token,
            http,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn health(&self) -> Result<HealthStatus, ClientError> {
        self.json(self.http.get(self.url("health"))).await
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
        Ok(self.send(request).await?.json().await?)
    }

    /// The answer to the request, if it is a success.
    async fn send(&self, request: RequestBuilder) -> Result<Response, ClientError> {
        let response = self.apply_auth(request).send().await?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(refusal(response).await)
    }

    fn apply_auth(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.token {
            Some(token) => req.bearer_auth(token),
            None => req,
        }
    }
}

async fn refusal(response: Response) -> ClientError {
    let status = response.status().as_u16();
    let is_problem = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok()?.split(';').next())
        .is_some_and(|media_type| {
            media_type
                .trim()
                .eq_ignore_ascii_case("application/problem+json")
        });
    let body = error_body(response).await;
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
    let (prefix, authority_and_rest) = match trimmed.split_once("://") {
        Some((scheme, rest)) => {
            let trimmed_rest = rest.trim_start_matches(['/', '\\']);
            let extra = &rest[..rest.len() - trimmed_rest.len()];
            (format!("{scheme}://{extra}"), trimmed_rest)
        }
        None => (String::new(), trimmed),
    };
    let authority_end = authority_and_rest
        .find(['/', '\\', '?', '#'])
        .unwrap_or(authority_and_rest.len());
    let (authority, rest) = authority_and_rest.split_at(authority_end);
    if let Some((_, host)) = authority.rsplit_once('@') {
        format!("{prefix}[REDACTED]@{host}{rest}")
    } else {
        trimmed.to_owned()
    }
}

fn normalize_base_url(raw: &str) -> Result<String, ClientError> {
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
        url::Url::parse(trimmed).map_err(|_| ClientError::InvalidBaseUrl(redact_raw_url(raw)))?;
    let has_credentials = !parsed.username().is_empty() || parsed.password().is_some();
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || has_credentials
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ClientError::InvalidBaseUrl(redact_raw_url(raw)));
    }
    Ok(parsed.as_str().trim_end_matches('/').to_owned())
}

#[cfg(test)]
mod tests {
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
