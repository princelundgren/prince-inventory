use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use prince_inventory_core::{
    ArchivedFilter, ItemId, Page, PageRequest, Tag, TagCount, TagDraft, TagId, TagMode,
};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::{FormQuery, JsonBody, PathParam, QueryParams, given};
use super::item_filter::{FieldParameters, PropertyParameters, item_filter};
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct TagListQuery {
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many records to skip
    offset: Option<i64>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct TagCountsQuery {
    /// Words an item must all have, each matching from the start of a word
    #[serde(default, deserialize_with = "given")]
    q: Option<String>,
    /// Whether archived items count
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
    /// Only items whose integer or float custom field is at least this, as `key=number`; an item
    /// must meet every bound
    #[serde(default)]
    field_min: Vec<String>,
    /// Only items whose integer or float custom field is at most this, as `key=number`; an item
    /// must meet every bound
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

/// List tags by name
#[utoipa::path(
    get,
    path = "/tags",
    params(TagListQuery),
    responses((status = 200, description = "One page of tags", body = Page<Tag>), Problems)
)]
pub(super) async fn list_tags(
    State(service): State<Service>,
    QueryParams(query): QueryParams<TagListQuery>,
) -> Result<Json<Page<Tag>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    Ok(Json(service.list_tags(page).await?))
}

/// List tags used by matching items with their item counts
#[utoipa::path(
    get,
    path = "/tags/counts",
    params(TagCountsQuery),
    responses(
        (status = 200, description = "Tags with matching item counts, most used first", body = Vec<TagCount>),
        Problems
    )
)]
pub(super) async fn list_tag_counts(
    State(service): State<Service>,
    FormQuery(query): FormQuery<TagCountsQuery>,
) -> Result<Json<Vec<TagCount>>, ApiError> {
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
    Ok(Json(
        service.list_tag_counts(&filter, query.q.as_deref()).await?,
    ))
}

/// Create a tag
#[utoipa::path(
    post,
    path = "/tags",
    request_body = TagDraft,
    responses(
        (status = 201, description = "The stored tag", body = Tag,
            headers(("Location" = String, description = "The path of the tag"))),
        Problems
    )
)]
pub(super) async fn create_tag(
    State(service): State<Service>,
    JsonBody(draft): JsonBody<TagDraft>,
) -> Result<Created<Tag>, ApiError> {
    let tag = service.create_tag(&draft.name).await?;
    Ok(created(format!("/api/v1/tags/{}", tag.id.0), tag))
}

/// Read a tag
#[utoipa::path(
    get,
    path = "/tags/{id}",
    params(("id" = i64, Path, description = "The tag")),
    responses((status = 200, description = "The tag", body = Tag), Problems)
)]
pub(super) async fn get_tag(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<Tag>, ApiError> {
    Ok(Json(service.get_tag(TagId(id)).await?))
}

/// Rename a tag
#[utoipa::path(
    patch,
    path = "/tags/{id}",
    params(("id" = i64, Path, description = "The tag")),
    request_body = TagDraft,
    responses((status = 200, description = "The renamed tag", body = Tag), Problems)
)]
pub(super) async fn rename_tag(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    JsonBody(draft): JsonBody<TagDraft>,
) -> Result<Json<Tag>, ApiError> {
    Ok(Json(service.rename_tag(TagId(id), &draft.name).await?))
}

/// Delete a tag and take it off every item
#[utoipa::path(
    delete,
    path = "/tags/{id}",
    params(("id" = i64, Path, description = "The tag")),
    responses((status = 204, description = "The tag is gone"), Problems)
)]
pub(super) async fn delete_tag(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError> {
    service.delete_tag(TagId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// List the tags of an item by name
#[utoipa::path(
    get,
    path = "/items/{id}/tags",
    params(("id" = i64, Path, description = "The item")),
    responses((status = 200, description = "The item's tags", body = Vec<Tag>), Problems)
)]
pub(super) async fn list_item_tags(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<Vec<Tag>>, ApiError> {
    Ok(Json(service.item_tags(ItemId(id)).await?))
}

/// Give an item a tag
#[utoipa::path(
    put,
    path = "/items/{id}/tags/{tag_id}",
    params(
        ("id" = i64, Path, description = "The item"),
        ("tag_id" = i64, Path, description = "The tag"),
    ),
    responses((status = 204, description = "The item has the tag"), Problems)
)]
pub(super) async fn add_item_tag(
    State(service): State<Service>,
    PathParam((id, tag_id)): PathParam<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    service.add_item_tag(ItemId(id), TagId(tag_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Take a tag off an item
#[utoipa::path(
    delete,
    path = "/items/{id}/tags/{tag_id}",
    params(
        ("id" = i64, Path, description = "The item"),
        ("tag_id" = i64, Path, description = "The tag"),
    ),
    responses((status = 204, description = "The item does not have the tag"), Problems)
)]
pub(super) async fn remove_item_tag(
    State(service): State<Service>,
    PathParam((id, tag_id)): PathParam<(i64, i64)>,
) -> Result<StatusCode, ApiError> {
    service.remove_item_tag(ItemId(id), TagId(tag_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
