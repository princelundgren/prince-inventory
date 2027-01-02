//! Answers only to the names the server is known by. Without that, a page whose own name is made
//! to resolve to this server (DNS rebinding) could reach it as its own.

use std::net::IpAddr;
use std::str::FromStr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::uri::Authority;
use axum::http::{HeaderMap, Uri, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use thiserror::Error;
use url::Url;

use crate::api::ApiError;

/// A URL the server is reached by. Its host name is one the server answers to; its scheme, host
/// and port are where passkeys work, if the scheme is `https`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUrl {
    host: String,
    origin: Url,
}

/// Why text is no [`PublicUrl`].
#[derive(Debug, Error)]
#[error("expected an http or https URL with a host, such as https://inventory.example.com")]
pub struct PublicUrlError;

impl PublicUrl {
    /// The scheme, host and port, for paths to be appended to: the server is only at the root, and
    /// a user name or password in the URL is nobody else's to read.
    pub(crate) fn base(&self) -> String {
        self.origin.origin().ascii_serialization()
    }
}

impl FromStr for PublicUrl {
    type Err = PublicUrlError;

    fn from_str(url: &str) -> Result<Self, Self::Err> {
        let origin = Url::parse(url).map_err(|_| PublicUrlError)?;
        let url: Uri = url.parse().map_err(|_| PublicUrlError)?;
        let is_web = matches!(url.scheme_str(), Some("http" | "https"));
        match url.host() {
            Some(host) if is_web && !host.is_empty() => Ok(Self {
                host: host.to_owned(),
                origin,
            }),
            _ => Err(PublicUrlError),
        }
    }
}

/// The host whose passkeys work at `origin`: `localhost` at any port, or the host of an `https`
/// public URL with that very origin.
pub(crate) fn passkey_host(public_urls: &[PublicUrl], origin: &Url) -> Option<String> {
    let host = origin.domain()?;
    let is_local = host == "localhost" && matches!(origin.scheme(), "http" | "https");
    let is_public = origin.scheme() == "https"
        && public_urls
            .iter()
            .any(|public| public.origin.origin() == origin.origin());
    (is_local || is_public).then(|| host.to_owned())
}

/// Answers 403 to a request whose `Host` is not `localhost`, an IP address or a public host.
pub(crate) async fn refuse_unknown(
    State(public_urls): State<Arc<[PublicUrl]>>,
    request: Request,
    next: Next,
) -> Response {
    if is_known(request.headers(), &public_urls) {
        return next.run(request).await;
    }
    let not_stored = [(header::CACHE_CONTROL, "no-store")];
    (not_stored, ApiError::unknown_host()).into_response()
}

fn is_known(headers: &HeaderMap, public_urls: &[PublicUrl]) -> bool {
    let mut hosts = headers.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return false;
    };
    let Ok(authority) = Authority::try_from(host.as_bytes()) else {
        return false;
    };
    // `Authority` takes user information, which a `Host` has none of.
    if authority.as_str().contains('@') {
        return false;
    }
    let name = authority.host();
    let unbracketed = name.strip_prefix('[').and_then(|n| n.strip_suffix(']'));
    unbracketed.unwrap_or(name).parse::<IpAddr>().is_ok()
        || name.eq_ignore_ascii_case("localhost")
        || public_urls
            .iter()
            .any(|url| url.host.eq_ignore_ascii_case(name))
}
