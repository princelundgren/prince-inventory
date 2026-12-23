use axum::Json;
use axum::extract::State;
use prince_inventory_core::{ArchivedFilter, Item, ItemDraft, ItemId, Page, PageRequest};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::{JsonBody, PathParam, QueryParams};
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemListQuery {
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many records to skip
    offset: Option<i64>,
    #[serde(default)]
    #[param(inline)]
    archived: ArchivedFilter,
}

/// List items, oldest first
#[utoipa::path(
    get,
    path = "/items",
    params(ItemListQuery),
    responses((status = 200, description = "One page of items", body = Page<Item>), Problems)
)]
pub(super) async fn list_items(
    State(service): State<Service>,
    QueryParams(query): QueryParams<ItemListQuery>,
) -> Result<Json<Page<Item>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    Ok(Json(service.list_items(query.archived, page).await?))
}

/// Create an item
#[utoipa::path(
    post,
    path = "/items",
    request_body = ItemDraft,
    responses(
        (status = 201, description = "The stored item", body = Item,
            headers(("Location" = String, description = "The path of the item"))),
        Problems
    )
)]
pub(super) async fn create_item(
    State(service): State<Service>,
    JsonBody(draft): JsonBody<ItemDraft>,
) -> Result<Created<Item>, ApiError> {
    let item = service.create_item(&draft).await?;
    Ok(created(format!("/api/v1/items/{}", item.id.0), item))
}

/// Read an item
#[utoipa::path(
    get,
    path = "/items/{id}",
    params(("id" = i64, Path, description = "The item")),
    responses((status = 200, description = "The item", body = Item), Problems)
)]
pub(super) async fn get_item(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<Item>, ApiError> {
    Ok(Json(service.get_item(ItemId(id)).await?))
}
