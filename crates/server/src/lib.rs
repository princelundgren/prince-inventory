mod api;
mod blob;
pub mod db;
pub mod service;
#[cfg(feature = "embed-web")]
pub mod web;

use axum::Router;
use axum::middleware;
use tower_http::trace::TraceLayer;

pub use api::openapi_document;
use service::Service;

/// The API, and with the `embed-web` feature the web app, served from `service`.
pub fn build_router(service: Service) -> Router {
    let router = api::router(service);

    #[cfg(feature = "embed-web")]
    let router = router.fallback(web::static_or_spa);
    #[cfg(not(feature = "embed-web"))]
    let router = router.fallback(async || api::ApiError::unknown_path());

    // Layers wrap only the routes and fallbacks added before them.
    router
        .layer(middleware::from_fn(api::unread_bodies))
        .layer(TraceLayer::new_for_http())
}
