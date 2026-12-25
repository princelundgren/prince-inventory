use axum::Json;
use axum::extract::State;
use prince_inventory_core::{
    EntityType, FieldDefinition, FieldDeleteMode, FieldDeletion, FieldDraft, FieldKey, FieldOrder,
    PresetRequest,
};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::{JsonBody, PathParam, QueryParams};
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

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
