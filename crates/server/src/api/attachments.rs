use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, ItemId, LocationId, Page, PageRequest,
};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::{PathParam, QueryParams};
use super::problem::{ApiError, Problems};
use crate::service::Service;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct AttachmentListQuery {
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many records to skip
    offset: Option<i64>,
}

async fn list(
    service: &Service,
    target: AttachmentTarget,
    query: AttachmentListQuery,
) -> Result<Json<Page<Attachment>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    Ok(Json(service.list_attachments(target, page).await?))
}

/// List the attachments of an item, oldest first
#[utoipa::path(
    get,
    path = "/items/{id}/attachments",
    params(("id" = i64, Path, description = "The item"), AttachmentListQuery),
    responses(
        (status = 200, description = "One page of attachments", body = Page<Attachment>),
        Problems
    )
)]
pub(super) async fn list_item_attachments(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<AttachmentListQuery>,
) -> Result<Json<Page<Attachment>>, ApiError> {
    list(&service, AttachmentTarget::Item(ItemId(id)), query).await
}

/// List the attachments of a location, oldest first
#[utoipa::path(
    get,
    path = "/locations/{id}/attachments",
    params(("id" = i64, Path, description = "The location"), AttachmentListQuery),
    responses(
        (status = 200, description = "One page of attachments", body = Page<Attachment>),
        Problems
    )
)]
pub(super) async fn list_location_attachments(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<AttachmentListQuery>,
) -> Result<Json<Page<Attachment>>, ApiError> {
    list(&service, AttachmentTarget::Location(LocationId(id)), query).await
}

/// Read what is recorded about an attachment
#[utoipa::path(
    get,
    path = "/attachments/{id}",
    params(("id" = i64, Path, description = "The attachment")),
    responses((status = 200, description = "The attachment", body = Attachment), Problems)
)]
pub(super) async fn get_attachment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<Attachment>, ApiError> {
    Ok(Json(service.get_attachment(AttachmentId(id)).await?))
}

/// Delete an attachment
#[utoipa::path(
    delete,
    path = "/attachments/{id}",
    params(("id" = i64, Path, description = "The attachment")),
    responses((status = 204, description = "The attachment is gone"), Problems)
)]
pub(super) async fn delete_attachment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError> {
    service.delete_attachment(AttachmentId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
