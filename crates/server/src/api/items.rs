use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use prince_inventory_core::{
    ArchivedFilter, Item, ItemDraft, ItemId, ItemPatch, ItemRanges, LabelCode, Page, PageRequest,
    QuantityAdjustment, TagMode,
};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::{FormQuery, JsonBody, PathParam, given};
use super::item_filter::{FieldParameters, MatchingItemsQuery, PropertyParameters, item_filter};
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::{Service, ServiceError};

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct ItemListQuery {
    /// Page size from 1 to 200; 50 if left out
    #[serde(default, deserialize_with = "given")]
    limit: Option<i64>,
    /// How many records to skip
    #[serde(default, deserialize_with = "given")]
    offset: Option<i64>,
    #[serde(default)]
    #[param(inline)]
    archived: ArchivedFilter,
    /// Only items in this location
    #[serde(default, deserialize_with = "given")]
    location: Option<i64>,
    /// With `location`: whether items in the locations inside it count too
    #[serde(default, deserialize_with = "given")]
    nested: Option<bool>,
    /// Only items with this tag; combined according to `tag_mode`
    #[serde(default)]
    tag: Vec<i64>,
    /// How repeated `tag` parameters combine: `all` (default) or `any`
    #[serde(default)]
    #[param(inline)]
    tag_mode: TagMode,
    /// Only items whose custom field has this value, or has it among its choices, as `key=value`;
    /// repeated values for the same key combine with OR, different keys with AND
    #[serde(default)]
    field: Vec<String>,
    /// Only items whose number or date custom field is at least this, as `key=number` or
    /// `key=2027-01-31`; an item must meet every bound
    #[serde(default)]
    field_min: Vec<String>,
    /// Only items whose number or date custom field is at most this, as `key=number` or
    /// `key=2027-01-31`; an item must meet every bound
    #[serde(default)]
    field_max: Vec<String>,
    /// Only items with this in their name, ignoring case
    #[serde(default, deserialize_with = "given")]
    name: Option<String>,
    /// Only items with at least this quantity
    #[serde(default, deserialize_with = "given")]
    quantity_min: Option<i64>,
    /// Only items with at most this quantity
    #[serde(default, deserialize_with = "given")]
    quantity_max: Option<i64>,
    /// Only items added at or after this time, as `2027-01-31T00:00:00Z` or with an offset
    #[serde(default, deserialize_with = "given")]
    created_from: Option<String>,
    /// Only items added before this time
    #[serde(default, deserialize_with = "given")]
    created_before: Option<String>,
    /// Only items changed at or after this time
    #[serde(default, deserialize_with = "given")]
    updated_from: Option<String>,
    /// Only items changed before this time
    #[serde(default, deserialize_with = "given")]
    updated_before: Option<String>,
}

/// List items, newest first
#[utoipa::path(
    get,
    path = "/items",
    params(ItemListQuery),
    responses((status = 200, description = "One page of items", body = Page<Item>), Problems)
)]
pub(super) async fn list_items(
    State(service): State<Service>,
    FormQuery(query): FormQuery<ItemListQuery>,
) -> Result<Json<Page<Item>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    let filter = item_filter(
        query.archived,
        query.location,
        query.nested,
        &query.tag,
        query.tag_mode,
        FieldParameters {
            equal: &query.field,
            min: &query.field_min,
            max: &query.field_max,
        },
        PropertyParameters {
            name: query.name.as_deref(),
            quantity_min: query.quantity_min,
            quantity_max: query.quantity_max,
            created_from: query.created_from.as_deref(),
            created_before: query.created_before.as_deref(),
            updated_from: query.updated_from.as_deref(),
            updated_before: query.updated_before.as_deref(),
        },
    )?;
    Ok(Json(service.list_items(&filter, page).await?))
}

/// Give the lowest and highest quantity, creation time and update time of the matching items
#[utoipa::path(
    get,
    path = "/items/ranges",
    params(MatchingItemsQuery),
    responses((status = 200, description = "Where the matching items' properties end", body = ItemRanges), Problems)
)]
pub(super) async fn item_ranges(
    State(service): State<Service>,
    FormQuery(query): FormQuery<MatchingItemsQuery>,
) -> Result<Json<ItemRanges>, ApiError> {
    let filter = query.filter()?;
    Ok(Json(
        service.item_ranges(&filter, query.q.as_deref()).await?,
    ))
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

/// Read the item with a label code
#[utoipa::path(
    get,
    path = "/items/by-code/{code}",
    params(("code" = String, Path, description = "The label code, in any case")),
    responses((status = 200, description = "The item", body = Item), Problems)
)]
pub(super) async fn get_item_by_code(
    State(service): State<Service>,
    PathParam(code): PathParam<String>,
) -> Result<Json<Item>, ApiError> {
    // Text that is no code is the code of no item.
    let code = LabelCode::parse(&code).map_err(|_| ServiceError::CodeNotFound)?;
    Ok(Json(service.item_by_code(&code).await?))
}

/// Change the members the patch names, RFC 7396
#[utoipa::path(
    patch,
    path = "/items/{id}",
    params(("id" = i64, Path, description = "The item")),
    request_body = ItemPatch,
    responses((status = 200, description = "The patched item", body = Item), Problems)
)]
pub(super) async fn patch_item(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    JsonBody(patch): JsonBody<ItemPatch>,
) -> Result<Json<Item>, ApiError> {
    Ok(Json(service.patch_item(ItemId(id), &patch).await?))
}

/// Delete an item with its attachments and comments
#[utoipa::path(
    delete,
    path = "/items/{id}",
    params(("id" = i64, Path, description = "The item")),
    responses((status = 204, description = "The item is gone"), Problems)
)]
pub(super) async fn delete_item(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError> {
    service.delete_item(ItemId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Add to or take from an item's quantity
#[utoipa::path(
    post,
    path = "/items/{id}/adjust",
    params(("id" = i64, Path, description = "The item")),
    request_body = QuantityAdjustment,
    responses((status = 200, description = "The adjusted item", body = Item), Problems)
)]
pub(super) async fn adjust_quantity(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    JsonBody(adjustment): JsonBody<QuantityAdjustment>,
) -> Result<Json<Item>, ApiError> {
    Ok(Json(
        service
            .adjust_quantity(ItemId(id), adjustment.delta)
            .await?,
    ))
}
