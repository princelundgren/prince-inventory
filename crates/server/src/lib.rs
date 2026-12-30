mod api;
mod blob;
mod connections;
pub mod db;
mod host;
pub mod service;
pub mod sign_in;
mod thumbnails;
mod token;
#[cfg(feature = "embed-web")]
pub mod web;

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderValue, header};
use axum::middleware;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

pub use api::openapi_document;
pub use connections::{ConnectionLimits, serve};
pub use host::{PublicUrl, PublicUrlError};
use service::Service;

/// The default of `max_upload_bytes`, 100 MiB.
pub const DEFAULT_MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
/// The default of `max_import_bytes`, 10 GiB.
pub const DEFAULT_MAX_IMPORT_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// Astryx adds `<style>` elements at runtime and takes no nonce, and the item form previews a
/// chosen photo from a `blob:` address.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; \
                                       object-src 'none'; base-uri 'none'; frame-ancestors 'none'; \
                                       form-action 'self'; img-src 'self' blob:";

/// How [`build_router`] serves a [`Service`].
pub struct ServerOptions {
    /// The largest file an upload can have.
    pub max_upload_bytes: u64,
    /// The most bytes an archive to restore can have, as sent and as unpacked.
    pub max_import_bytes: u64,
    /// The token that lets first-run setup choose the password; without one, setup is refused.
    pub setup_token: Option<String>,
    /// The URLs whose host names the server answers to, besides `localhost` and IP addresses.
    /// Passkeys work at one only if it is `https` and has the port that browsers use.
    pub public_urls: Vec<PublicUrl>,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            max_import_bytes: DEFAULT_MAX_IMPORT_BYTES,
            setup_token: None,
            public_urls: Vec::new(),
        }
    }
}

/// The API, and with the `embed-web` feature the web app, served from `service`.
pub fn build_router(service: Service, mut options: ServerOptions) -> Router {
    let public_urls: Arc<[PublicUrl]> = std::mem::take(&mut options.public_urls).into();
    let router = api::router(service, options, public_urls.clone());

    #[cfg(feature = "embed-web")]
    let router = router.fallback(web::static_or_spa);
    #[cfg(not(feature = "embed-web"))]
    let router = router.fallback(async || api::ApiError::unknown_path());

    // Layers wrap only the routes and fallbacks added before them.
    router
        .layer(middleware::from_fn_with_state(
            public_urls,
            host::refuse_unknown,
        ))
        .layer(middleware::from_fn(api::unread_bodies))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CONTENT_SECURITY_POLICY),
        ))
        // The default logs every 5xx answer, so a stranger could fill the log with refusals; a 500
        // is logged with its cause where it happens.
        .layer(TraceLayer::new_for_http().on_failure(()))
}
