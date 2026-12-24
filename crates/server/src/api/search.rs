use axum::Json;
use axum::extract::State;
use prince_inventory_core::{ArchivedFilter, Item, Page, PageRequest};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::QueryParams;
use super::problem::{ApiError, Problems};
use crate::service::Service;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct SearchQuery {
    /// Words an item must all have; the last also matches as a prefix
    q: String,
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many records to skip
    offset: Option<i64>,
    #[serde(default)]
    #[param(inline)]
    archived: ArchivedFilter,
}

/// Search items, best match first
#[utoipa::path(
    get,
    path = "/search",
    params(SearchQuery),
    responses((status = 200, description = "One page of matches", body = Page<Item>), Problems)
)]
pub(super) async fn search_items(
    State(service): State<Service>,
    QueryParams(query): QueryParams<SearchQuery>,
) -> Result<Json<Page<Item>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    let items = service
        .search_items(&query.q, &query.archived.into(), page)
        .await?;
    Ok(Json(items))
}
