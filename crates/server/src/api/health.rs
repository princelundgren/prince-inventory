use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use prince_inventory_core::HealthStatus;

use crate::service::Service;

/// Whether the server and its database answer
#[utoipa::path(
    get,
    path = "/health",
    responses(
        (status = 200, description = "The server is healthy", body = HealthStatus),
        (status = 503, description = "The database does not answer", body = HealthStatus),
    )
)]
pub(super) async fn health(State(service): State<Service>) -> (StatusCode, Json<HealthStatus>) {
    let (code, status) = match service.check_database().await {
        Ok(()) => (StatusCode::OK, "ok"),
        Err(error) => {
            tracing::error!(?error, "database health check failed");
            (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
        }
    };
    let body = HealthStatus {
        status: status.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    (code, Json(body))
}
