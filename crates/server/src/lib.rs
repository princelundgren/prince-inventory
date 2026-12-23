mod blob;
pub mod db;
pub mod service;
#[cfg(feature = "embed-web")]
pub mod web;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use prince_inventory_core::HealthStatus;
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
struct AppState {
    pool: SqlitePool,
}

pub fn build_router(pool: SqlitePool) -> Router {
    let router = Router::new()
        .route("/api/v1/health", get(health))
        .with_state(AppState { pool });

    #[cfg(feature = "embed-web")]
    let router = router.fallback(web::static_or_spa);

    router.layer(TraceLayer::new_for_http())
}

async fn health(State(state): State<AppState>) -> Response {
    match sqlx::query("SELECT 1").execute(&state.pool).await {
        Ok(_) => (
            StatusCode::OK,
            Json(HealthStatus {
                status: "ok".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            }),
        )
            .into_response(),
        Err(err) => {
            tracing::error!(error = %err, "database health check failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(HealthStatus {
                    status: "unavailable".to_owned(),
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                }),
            )
                .into_response()
        }
    }
}
