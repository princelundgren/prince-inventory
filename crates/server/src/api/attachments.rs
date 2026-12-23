use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::{Extension, Json};
use http_body_util::BodyExt;
use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, Filename, ItemId, LocationId, MimeType, Page,
    PageRequest, ValidationError,
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use super::extract::{PathParam, QueryParams};
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

#[derive(Clone, Copy)]
pub(super) struct UploadLimit(pub(super) u64);

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct UploadQuery {
    /// The name of the file, without any directory
    filename: String,
}

/// Any file, as the raw request body.
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
#[allow(dead_code)]
pub(super) struct FileContent(Vec<u8>);

async fn upload(
    service: &Service,
    UploadLimit(limit): UploadLimit,
    target: AttachmentTarget,
    query: UploadQuery,
    headers: &HeaderMap,
    body: Body,
) -> Result<Created<Attachment>, ApiError> {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|length| length > limit) {
        return Err(ApiError::upload_too_large(limit));
    }
    let mime_type = match headers.get(header::CONTENT_TYPE) {
        Some(value) => value
            .to_str()
            .map_err(|_| ValidationError::InvalidMimeType)?,
        None => "application/octet-stream",
    };
    // Everything that can be refused without the file is refused before it is sent.
    Filename::parse(&query.filename)?;
    MimeType::parse(mime_type)?;
    service.require_target(target).await?;
    let bytes = receive(body, limit).await?;
    let attachment = service
        .attach(target, &query.filename, mime_type, bytes)
        .await?;
    let path = format!("/api/v1/attachments/{}", attachment.id.0);
    Ok(created(path, attachment))
}

/// The whole body, unless it is longer than `limit` bytes.
async fn receive(mut body: Body, limit: u64) -> Result<Vec<u8>, ApiError> {
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|error| {
            let detail = format!("the body could not be read: {error}");
            ApiError::rejected(StatusCode::BAD_REQUEST, detail)
        })?;
        if let Ok(data) = frame.into_data() {
            if (bytes.len() + data.len()) as u64 > limit {
                return Err(ApiError::upload_too_large(limit));
            }
            bytes.extend_from_slice(&data);
        }
    }
    Ok(bytes)
}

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

/// Attach a file to an item
#[utoipa::path(
    post,
    path = "/items/{id}/attachments",
    params(("id" = i64, Path, description = "The item"), UploadQuery),
    request_body(content = inline(FileContent), content_type = "*/*"),
    responses(
        (status = 201, description = "The stored attachment", body = Attachment,
            headers(("Location" = String, description = "The path of the attachment"))),
        Problems
    )
)]
pub(super) async fn upload_item_attachment(
    State(service): State<Service>,
    Extension(limit): Extension<UploadLimit>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Created<Attachment>, ApiError> {
    let target = AttachmentTarget::Item(ItemId(id));
    upload(&service, limit, target, query, &headers, body).await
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

/// Attach a file to a location
#[utoipa::path(
    post,
    path = "/locations/{id}/attachments",
    params(("id" = i64, Path, description = "The location"), UploadQuery),
    request_body(content = inline(FileContent), content_type = "*/*"),
    responses(
        (status = 201, description = "The stored attachment", body = Attachment,
            headers(("Location" = String, description = "The path of the attachment"))),
        Problems
    )
)]
pub(super) async fn upload_location_attachment(
    State(service): State<Service>,
    Extension(limit): Extension<UploadLimit>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Created<Attachment>, ApiError> {
    let target = AttachmentTarget::Location(LocationId(id));
    upload(&service, limit, target, query, &headers, body).await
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
