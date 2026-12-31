//! The people of the household.

use axum::Json;
use axum::extract::State;
use prince_inventory_core::PersonSummary;

use super::problem::{ApiError, Problems};
use crate::service::Service;

/// List the people who are not removed, by name
#[utoipa::path(
    get,
    path = "/people",
    responses((status = 200, description = "The people", body = Vec<PersonSummary>), Problems)
)]
pub(super) async fn list_people(
    State(service): State<Service>,
) -> Result<Json<Vec<PersonSummary>>, ApiError> {
    Ok(Json(service.list_people().await?))
}
