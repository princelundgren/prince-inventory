mod api;
mod blob;
pub mod db;
pub mod service;
pub mod sign_in;
mod token;
#[cfg(feature = "embed-web")]
pub mod web;

use axum::Router;
use axum::middleware;
use tower_http::trace::TraceLayer;

pub use api::openapi_document;
use service::Service;

/// The default of `max_upload_bytes`, 100 MiB.
pub const DEFAULT_MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

/// How [`build_router`] serves a [`Service`].
pub struct ServerOptions {
    /// The largest file an upload can have.
    pub max_upload_bytes: u64,
    /// The token that lets first-run setup choose the password; without one, setup is refused.
    pub setup_token: Option<String>,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            max_upload_bytes: DEFAULT_MAX_UPLOAD_BYTES,
            setup_token: None,
        }
    }
}

/// The API, and with the `embed-web` feature the web app, served from `service`.
pub fn build_router(service: Service, options: ServerOptions) -> Router {
    let router = api::router(service, options);

    #[cfg(feature = "embed-web")]
    let router = router.fallback(web::static_or_spa);
    #[cfg(not(feature = "embed-web"))]
    let router = router.fallback(async || api::ApiError::unknown_path());

    // Layers wrap only the routes and fallbacks added before them.
    router
        .layer(middleware::from_fn(api::unread_bodies))
        .layer(TraceLayer::new_for_http())
}
