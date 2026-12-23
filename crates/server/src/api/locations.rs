use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use prince_inventory_core::{
    DeleteMode, Location, LocationDraft, LocationId, LocationNode, LocationPatch, Page, PageRequest,
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use super::extract::{JsonBody, PathParam, QueryParams};
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct LocationListQuery {
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many records to skip
    offset: Option<i64>,
}

#[derive(Default, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    RefuseIfNotEmpty,
    ReassignTo,
    Unlink,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct LocationDeleteQuery {
    /// What happens to the items and child locations in it
    #[serde(default)]
    #[param(inline)]
    mode: Mode,
    /// Where `reassign_to` moves them; refused with any other mode
    target: Option<i64>,
}

impl LocationDeleteQuery {
    fn into_mode(self) -> Result<DeleteMode, ApiError> {
        match (self.mode, self.target) {
            (Mode::RefuseIfNotEmpty, None) => Ok(DeleteMode::RefuseIfNotEmpty),
            (Mode::Unlink, None) => Ok(DeleteMode::Unlink),
            (Mode::ReassignTo, Some(target)) => Ok(DeleteMode::ReassignTo(LocationId(target))),
            _ => Err(ApiError::rejected(
                StatusCode::BAD_REQUEST,
                "target goes with mode=reassign_to, and only with it".to_owned(),
            )),
        }
    }
}

/// List locations, oldest first
#[utoipa::path(
    get,
    path = "/locations",
    params(LocationListQuery),
    responses((status = 200, description = "One page of locations", body = Page<Location>), Problems)
)]
pub(super) async fn list_locations(
    State(service): State<Service>,
    QueryParams(query): QueryParams<LocationListQuery>,
) -> Result<Json<Page<Location>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    Ok(Json(service.list_locations(page).await?))
}

/// All locations as a tree
#[utoipa::path(
    get,
    path = "/locations/tree",
    responses((status = 200, description = "The top-level locations", body = Vec<LocationNode>),
        Problems)
)]
pub(super) async fn location_tree(
    State(service): State<Service>,
) -> Result<Json<Vec<LocationNode>>, ApiError> {
    Ok(Json(service.location_tree().await?))
}

/// Create a location
#[utoipa::path(
    post,
    path = "/locations",
    request_body = LocationDraft,
    responses(
        (status = 201, description = "The stored location", body = Location,
            headers(("Location" = String, description = "The path of the location"))),
        Problems
    )
)]
pub(super) async fn create_location(
    State(service): State<Service>,
    JsonBody(draft): JsonBody<LocationDraft>,
) -> Result<Created<Location>, ApiError> {
    let location = service.create_location(&draft).await?;
    Ok(created(
        format!("/api/v1/locations/{}", location.id.0),
        location,
    ))
}

/// Read a location
#[utoipa::path(
    get,
    path = "/locations/{id}",
    params(("id" = i64, Path, description = "The location")),
    responses((status = 200, description = "The location", body = Location), Problems)
)]
pub(super) async fn get_location(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<Location>, ApiError> {
    Ok(Json(service.get_location(LocationId(id)).await?))
}

/// Change the members the patch names, RFC 7396
#[utoipa::path(
    patch,
    path = "/locations/{id}",
    params(("id" = i64, Path, description = "The location")),
    request_body = LocationPatch,
    responses((status = 200, description = "The patched location", body = Location), Problems)
)]
pub(super) async fn patch_location(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    JsonBody(patch): JsonBody<LocationPatch>,
) -> Result<Json<Location>, ApiError> {
    Ok(Json(service.patch_location(LocationId(id), &patch).await?))
}

/// Delete a location; items are never deleted
#[utoipa::path(
    delete,
    path = "/locations/{id}",
    params(("id" = i64, Path, description = "The location"), LocationDeleteQuery),
    responses((status = 204, description = "The location is gone"), Problems)
)]
pub(super) async fn delete_location(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<LocationDeleteQuery>,
) -> Result<StatusCode, ApiError> {
    let mode = query.into_mode()?;
    service.delete_location(LocationId(id), mode).await?;
    Ok(StatusCode::NO_CONTENT)
}
