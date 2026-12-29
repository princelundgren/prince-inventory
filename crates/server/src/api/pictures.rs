use axum::http::header;
use axum::response::IntoResponse;
use prince_inventory_core::Picture;

use super::problem::Problems;

const INDEX: &str = include_str!("../../../../pictures/index.json");

/// List the names of the picture library, in the order of their ids
#[utoipa::path(
    get,
    path = "/pictures",
    responses((status = 200, description = "Every name", body = Vec<Picture>), Problems)
)]
pub(super) async fn list_pictures() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], INDEX)
}
