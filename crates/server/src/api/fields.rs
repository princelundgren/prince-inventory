use axum::Json;
use axum::extract::State;
use prince_inventory_core::{
    ArchivedFilter, EntityType, FieldDefinition, FieldDeleteMode, FieldDeletion, FieldDraft,
    FieldKey, FieldOrder, FieldValueCount, PresetRequest, TagMode, ValidationError,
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
pub(super) struct FieldValuesQuery {
    /// Words an item must all have, each matching from the start of a word (item fields only)
    #[serde(default, deserialize_with = "given")]
    q: Option<String>,
    /// Whether archived items count (item fields only)
    #[serde(default, deserialize_with = "given")]
    #[param(inline)]
    archived: Option<ArchivedFilter>,
    /// Only items in this location (item fields only)
    #[serde(default, deserialize_with = "given")]
    location: Option<i64>,
    /// With `location`: whether items in the locations inside it count too (item fields only)
    #[serde(default, deserialize_with = "given")]
    nested: Option<bool>,
    /// Only items with this tag; combined according to `tag_mode` (item fields only)
    #[serde(default)]
    tag: Vec<i64>,
    /// How repeated `tag` parameters combine: `all` (default) or `any` (item fields only)
    #[serde(default, deserialize_with = "given")]
    #[param(inline)]
    tag_mode: Option<TagMode>,
    /// Only items whose custom field has this value, or has it among its choices, as `key=value`;
    /// repeated values for the same key combine with OR, different keys with AND (item fields only)
    #[serde(default)]
    field: Vec<String>,
    /// Only items whose number or date custom field is at least this, as `key=number` or
    /// `key=2027-01-31`; an item must meet every bound (item fields only)
    #[serde(default)]
    field_min: Vec<String>,
    /// Only items whose number or date custom field is at most this, as `key=number` or
    /// `key=2027-01-31`; an item must meet every bound (item fields only)
    #[serde(default)]
    field_max: Vec<String>,
    /// Only items with this in their name, ignoring case (item fields only)
    #[serde(default, deserialize_with = "given")]
    name: Option<String>,
    /// Only items with at least this quantity (item fields only)
    #[serde(default, deserialize_with = "given")]
    quantity_min: Option<i64>,
    /// Only items with at most this quantity (item fields only)
    #[serde(default, deserialize_with = "given")]
    quantity_max: Option<i64>,
    /// Only items added at or after this time, as `2027-01-31T00:00:00Z` or with an offset (item fields only)
    #[serde(default, deserialize_with = "given")]
    created_from: Option<String>,
    /// Only items added before this time (item fields only)
    #[serde(default, deserialize_with = "given")]
    created_before: Option<String>,
    /// Only items changed at or after this time (item fields only)
    #[serde(default, deserialize_with = "given")]
    updated_from: Option<String>,
    /// Only items changed before this time (item fields only)
    #[serde(default, deserialize_with = "given")]
    updated_before: Option<String>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct FieldDeleteQuery {
    /// What happens to the values records hold for the field
    #[serde(default)]
    #[param(inline)]
    mode: FieldDeleteMode,
}

/// List the fields of items or locations by sort order
#[utoipa::path(
    get,
    path = "/fields/{entity_type}",
    params(("entity_type" = inline(EntityType), Path, description = "What has the fields")),
    responses((status = 200, description = "Every field", body = Vec<FieldDefinition>), Problems)
)]
pub(super) async fn list_fields(
    State(service): State<Service>,
    PathParam(entity): PathParam<EntityType>,
) -> Result<Json<Vec<FieldDefinition>>, ApiError> {
    Ok(Json(service.list_fields(entity).await?))
}

/// Change the order of the fields of items or locations
///
/// Nothing else about a field changes.
#[utoipa::path(
    put,
    path = "/fields/{entity_type}",
    params(("entity_type" = inline(EntityType), Path, description = "What has the fields")),
    request_body = FieldOrder,
    responses(
        (status = 200, description = "Every field in the new order", body = Vec<FieldDefinition>),
        Problems
    )
)]
pub(super) async fn reorder_fields(
    State(service): State<Service>,
    PathParam(entity): PathParam<EntityType>,
    JsonBody(order): JsonBody<FieldOrder>,
) -> Result<Json<Vec<FieldDefinition>>, ApiError> {
    Ok(Json(service.reorder_fields(entity, &order.keys).await?))
}

/// Add the item fields of a preset
#[utoipa::path(
    post,
    path = "/fields/presets",
    request_body = PresetRequest,
    responses(
        (status = 201, description = "The added fields", body = Vec<FieldDefinition>,
            headers(("Location" = String, description = "The path of the item fields"))),
        Problems
    )
)]
pub(super) async fn apply_field_preset(
    State(service): State<Service>,
    JsonBody(request): JsonBody<PresetRequest>,
) -> Result<Created<Vec<FieldDefinition>>, ApiError> {
    let fields = service.apply_field_preset(request.preset).await?;
    Ok(created("/api/v1/fields/item".to_owned(), fields))
}

/// Read a field
#[utoipa::path(
    get,
    path = "/fields/{entity_type}/{key}",
    params(
        ("entity_type" = inline(EntityType), Path, description = "What has the field"),
        ("key" = String, Path, description = "The field")
    ),
    responses((status = 200, description = "The field", body = FieldDefinition), Problems)
)]
pub(super) async fn get_field(
    State(service): State<Service>,
    PathParam((entity, key)): PathParam<(EntityType, FieldKey)>,
) -> Result<Json<FieldDefinition>, ApiError> {
    Ok(Json(service.get_field(entity, &key).await?))
}

/// List distinct stored values of a field with their record counts
#[utoipa::path(
    get,
    path = "/fields/{entity_type}/{key}/values",
    params(
        ("entity_type" = inline(EntityType), Path, description = "What has the field"),
        ("key" = String, Path, description = "The field"),
        FieldValuesQuery
    ),
    responses(
        (status = 200, description = "Distinct stored values, most used first", body = Vec<FieldValueCount>),
        Problems
    )
)]
pub(super) async fn list_field_values(
    State(service): State<Service>,
    PathParam((entity, key)): PathParam<(EntityType, FieldKey)>,
    FormQuery(query): FormQuery<FieldValuesQuery>,
) -> Result<Json<Vec<FieldValueCount>>, ApiError> {
    let has_item_filters = query.q.is_some()
        || query.archived.is_some()
        || query.location.is_some()
        || query.nested.is_some()
        || !query.tag.is_empty()
        || query.tag_mode.is_some()
        || !query.field.is_empty()
        || !query.field_min.is_empty()
        || !query.field_max.is_empty()
        || query.name.is_some()
        || query.quantity_min.is_some()
        || query.quantity_max.is_some()
        || query.created_from.is_some()
        || query.created_before.is_some()
        || query.updated_from.is_some()
        || query.updated_before.is_some();
    let values = match entity {
        EntityType::Location => {
            if has_item_filters {
                return Err(ValidationError::LocationFieldFiltersNotAllowed.into());
            }
            service
                .list_field_values(EntityType::Location, &key, None, None)
                .await?
        }
        EntityType::Item => {
            let filter = item_filter(
                query.archived.unwrap_or_default(),
                query.location,
                query.nested,
                &query.tag,
                query.tag_mode.unwrap_or_default(),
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
            service
                .list_field_values(EntityType::Item, &key, Some(&filter), query.q.as_deref())
                .await?
        }
    };
    Ok(Json(values))
}

/// Define a field under a new key
#[utoipa::path(
    post,
    path = "/fields/{entity_type}/{key}",
    params(
        ("entity_type" = inline(EntityType), Path, description = "What has the field"),
        ("key" = String, Path, description = "Lowercase letters, digits and underscores")
    ),
    request_body = FieldDraft,
    responses(
        (status = 201, description = "The stored field", body = FieldDefinition,
            headers(("Location" = String, description = "The path of the field"))),
        Problems
    )
)]
pub(super) async fn create_field(
    State(service): State<Service>,
    PathParam((entity, key)): PathParam<(EntityType, FieldKey)>,
    JsonBody(draft): JsonBody<FieldDraft>,
) -> Result<Created<FieldDefinition>, ApiError> {
    let field = service.create_field(entity, &key, &draft).await?;
    let path = format!("/api/v1/fields/{}/{}", entity.as_str(), key.as_str());
    Ok(created(path, field))
}

/// Replace every writable part of a field
///
/// The body is the field without `entity_type` and `key`.
#[utoipa::path(
    put,
    path = "/fields/{entity_type}/{key}",
    params(
        ("entity_type" = inline(EntityType), Path, description = "What has the field"),
        ("key" = String, Path, description = "The field")
    ),
    request_body = FieldDraft,
    responses((status = 200, description = "The new field", body = FieldDefinition), Problems)
)]
pub(super) async fn update_field(
    State(service): State<Service>,
    PathParam((entity, key)): PathParam<(EntityType, FieldKey)>,
    JsonBody(draft): JsonBody<FieldDraft>,
) -> Result<Json<FieldDefinition>, ApiError> {
    Ok(Json(service.update_field(entity, &key, &draft).await?))
}

/// Delete a field
#[utoipa::path(
    delete,
    path = "/fields/{entity_type}/{key}",
    params(
        ("entity_type" = inline(EntityType), Path, description = "What has the field"),
        ("key" = String, Path, description = "The field"),
        FieldDeleteQuery
    ),
    responses(
        (status = 200, description = "How many records lost a value", body = FieldDeletion),
        Problems
    )
)]
pub(super) async fn delete_field(
    State(service): State<Service>,
    PathParam((entity, key)): PathParam<(EntityType, FieldKey)>,
    QueryParams(query): QueryParams<FieldDeleteQuery>,
) -> Result<Json<FieldDeletion>, ApiError> {
    let discarded = service.delete_field(entity, &key, query.mode).await?;
    Ok(Json(FieldDeletion { discarded }))
}
