use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use http_body_util::BodyExt;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, Filename, ItemId, LocationId, MimeType, Page,
    PageRequest, ThumbnailSize, ValidationError, inline_image_mime,
};
use serde::Deserialize;
use tokio::sync::Semaphore;
use tokio_util::io::ReaderStream;
use utoipa::{IntoParams, ToSchema};

use super::extract::{PathParam, QueryParams, declared_length};
use super::gate::require_caller;
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

const CONCURRENT_UPLOADS: usize = 4;
const BODY_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const DOWNLOAD_CHUNK_BYTES: usize = 64 * 1024;
const THUMBNAIL_CACHE_CONTROL: &str = "private, no-cache";

/// Everything but the `attr-char` of RFC 8187.
const NOT_ATTR_CHAR: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'!')
    .remove(b'#')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b'-')
    .remove(b'.')
    .remove(b'^')
    .remove(b'_')
    .remove(b'`')
    .remove(b'|')
    .remove(b'~');

/// What bounds the memory uploads take, shared by all of them.
#[derive(Clone)]
pub(super) struct Uploads {
    max_bytes: u64,
    /// One for each upload whose bytes are in memory
    permits: Arc<Semaphore>,
}

impl Uploads {
    pub(super) fn new(max_bytes: u64) -> Self {
        Self {
            max_bytes,
            permits: Arc::new(Semaphore::new(CONCURRENT_UPLOADS)),
        }
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct UploadQuery {
    /// The name of the file, without any directory
    filename: String,
}

/// Any file, as raw bytes.
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
#[allow(dead_code)]
pub(super) struct FileContent(Vec<u8>);

async fn upload(
    service: &Service,
    uploads: Uploads,
    target: AttachmentTarget,
    query: UploadQuery,
    headers: &HeaderMap,
    body: Body,
) -> Result<Created<Attachment>, ApiError> {
    let limit = uploads.max_bytes;
    if declared_length(headers).is_some_and(|length| length > limit) {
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
    let permit = uploads
        .permits
        .try_acquire_owned()
        .map_err(|_| ApiError::too_many_uploads())?;
    let bytes = tokio::time::timeout(BODY_TIMEOUT, receive(body, limit))
        .await
        .map_err(|_| ApiError::body_too_slow())??;
    require_caller(service, headers).await?;
    let attachment = service
        .attach_holding(target, &query.filename, mime_type, bytes, permit)
        .await?;
    let path = format!("/api/v1/attachments/{}", attachment.id.0);
    Ok(created(path, attachment))
}

/// The whole body, unless it is longer than `limit` bytes.
pub(super) async fn receive(mut body: Body, limit: u64) -> Result<Vec<u8>, ApiError> {
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|error| ApiError::body_unreadable(&error))?;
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
    Extension(uploads): Extension<Uploads>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Created<Attachment>, ApiError> {
    let target = AttachmentTarget::Item(ItemId(id));
    upload(&service, uploads, target, query, &headers, body).await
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
    Extension(uploads): Extension<Uploads>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Created<Attachment>, ApiError> {
    let target = AttachmentTarget::Location(LocationId(id));
    upload(&service, uploads, target, query, &headers, body).await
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

/// The `Content-Type` and `Content-Disposition` to serve a file with.
fn presentation(attachment: &Attachment) -> (String, String) {
    let stored = attachment.mime_type.as_str();
    let essence = stored.split(';').next().unwrap_or(stored).trim();
    let inline = inline_image_mime(stored).or_else(|| {
        [
            ("application/pdf", "application/pdf"),
            ("text/plain", "text/plain; charset=utf-8"),
        ]
        .into_iter()
        .find_map(|(mime, sent)| essence.eq_ignore_ascii_case(mime).then_some(sent))
    });
    // An inline file is sent as a type written here, never the stored one: browsers take the last
    // of a comma-separated list, which a parameter could smuggle in.
    // Nothing else is sent under its own type, so no browser runs it, whatever its headers say.
    let (disposition, content_type) = match inline {
        Some(safe) => ("inline", safe),
        None => ("attachment", "application/octet-stream"),
    };
    let name = attachment.filename.as_str();
    let ascii_name: String = name
        .chars()
        .map(|c| match c {
            '"' | '\\' | '%' => '_',
            ' ' => c,
            c if c.is_ascii_graphic() => c,
            _ => '_',
        })
        .collect();
    let encoded_name = utf8_percent_encode(name, NOT_ATTR_CHAR);
    (
        content_type.to_owned(),
        format!("{disposition}; filename=\"{ascii_name}\"; filename*=UTF-8''{encoded_name}"),
    )
}

/// Download the file of an attachment
#[utoipa::path(
    get,
    path = "/attachments/{id}/content",
    params(("id" = i64, Path, description = "The attachment")),
    responses(
        (status = 200, description = "The file", body = inline(FileContent), content_type = "*/*",
            headers(("Content-Disposition" = String, description = "The file name"))),
        Problems
    )
)]
pub(super) async fn download_attachment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<Response, ApiError> {
    let (attachment, file) = service.open_attachment(AttachmentId(id)).await?;
    let (content_type, disposition) = presentation(&attachment);
    let headers = [
        (header::CONTENT_TYPE, content_type),
        (header::CONTENT_LENGTH, attachment.size_bytes.to_string()),
        (header::CONTENT_DISPOSITION, disposition),
    ];
    let body = Body::from_stream(ReaderStream::with_capacity(file, DOWNLOAD_CHUNK_BYTES));
    Ok((headers, body).into_response())
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct ThumbnailQuery {
    /// Thumbnail bounding box: `sm` (128 px), `md` (480 px, default), or `lg` (1200 px)
    #[serde(default)]
    #[param(inline)]
    size: ThumbnailSize,
}

/// Checks RFC 9110 §13.1.2 `If-None-Match` (weak comparison) against the strong `etag`.
fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    headers.get_all(header::IF_NONE_MATCH).iter().any(|value| {
        let Ok(raw) = value.to_str() else {
            return false;
        };
        if raw.trim() == "*" {
            return true;
        }
        raw.split(',').any(|candidate| {
            let candidate = candidate.trim();
            candidate.strip_prefix("W/").unwrap_or(candidate) == etag
        })
    })
}

/// Download a WebP thumbnail (or original fallback) of an image attachment
#[utoipa::path(
    get,
    path = "/attachments/{id}/thumbnail",
    params(
        ("id" = i64, Path, description = "The attachment"),
        ThumbnailQuery,
        ("If-None-Match" = Option<String>, Header, nullable = false, description = "An `ETag` from an earlier answer; a match gets `304`")
    ),
    responses(
        (status = 200, description = "A WebP thumbnail, or the original file when none can be made (AVIF, animated, damaged, too large, or unsupported colour profile)", body = inline(FileContent), content_type = "image/*",
            headers(
                ("ETag" = String, description = "Content-addressed tag for conditional revalidation, present on generated WebP thumbnails"),
                ("Cache-Control" = String, description = "`private, no-cache` on generated WebP thumbnails; `no-store` on original-file fallbacks")
            )),
        (status = 304, description = "Thumbnail unchanged since the client's cached ETag"),
        Problems
    )
)]
pub(super) async fn download_thumbnail(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<ThumbnailQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (attachment, original_mime) = service.thumbnail_target(AttachmentId(id)).await?;
    let thumbnail = service
        .open_thumbnail_for(&attachment, original_mime, query.size)
        .await?;
    let etag = format!(
        "\"{}-{}-{}\"",
        crate::blob::THUMBNAILS_VERSION,
        attachment.sha256.as_str(),
        query.size.as_str()
    );
    if thumbnail.is_generated && if_none_match_matches(&headers, &etag) {
        let response_headers = [
            (header::CACHE_CONTROL, THUMBNAIL_CACHE_CONTROL.to_owned()),
            (header::ETAG, etag),
        ];
        return Ok((StatusCode::NOT_MODIFIED, response_headers).into_response());
    }
    let response_headers = [
        (header::CONTENT_TYPE, thumbnail.content_type.to_owned()),
        (header::CONTENT_LENGTH, thumbnail.size_bytes.to_string()),
        (header::CONTENT_DISPOSITION, "inline".to_owned()),
    ];
    let body = Body::from_stream(ReaderStream::with_capacity(
        thumbnail.file,
        DOWNLOAD_CHUNK_BYTES,
    ));
    let response = (response_headers, body).into_response();
    if !thumbnail.is_generated {
        // The router adds `no-store`.
        return Ok(response);
    }
    let caching = [
        (header::CACHE_CONTROL, THUMBNAIL_CACHE_CONTROL.to_owned()),
        (header::ETAG, etag),
    ];
    Ok((caching, response).into_response())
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
