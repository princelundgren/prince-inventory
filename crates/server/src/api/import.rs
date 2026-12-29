use std::io;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::{Extension, Json};
use http_body_util::BodyExt;
use prince_inventory_core::{HomeboxFile, HomeboxImport};
use serde::Deserialize;
use utoipa::IntoParams;

use super::attachments::{FileContent, receive as receive_whole};
use super::export::Transfers;
use super::extract::{QueryParams, declared_length};
use super::gate::{credential, require_caller};
use super::problem::{ApiError, Problems};
use crate::service::{IncomingArchive, Service, ServiceError};

const BODY_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// The most bytes a Homebox file can have.
const MAX_HOMEBOX_BYTES: u64 = 16 * 1024 * 1024;

/// The most bytes an archive can have, as sent and as unpacked.
#[derive(Clone, Copy)]
pub(super) struct MaxImportBytes(pub(super) u64);

/// Restore an exported archive
///
/// Only into an inventory without items, locations, tags, custom fields, attachments and comments,
/// and all of it or nothing. An inventory that has the records of the archive already keeps them
/// as they are and gets the files put back, so a restore can be repeated and mends lost files.
/// One export or import runs at a time.
#[utoipa::path(
    put,
    path = "/import/archive",
    request_body(content = inline(FileContent), content_type = "application/gzip"),
    responses(
        (status = 204, description = "The inventory is the one of the archive"),
        Problems
    )
)]
pub(super) async fn import_archive(
    State(service): State<Service>,
    Extension(transfers): Extension<Transfers>,
    Extension(MaxImportBytes(limit)): Extension<MaxImportBytes>,
    headers: HeaderMap,
    body: Body,
) -> Result<StatusCode, ApiError> {
    if declared_length(&headers).is_some_and(|length| length > limit) {
        return Err(ServiceError::ArchiveTooLarge(limit).into());
    }
    let permit = transfers.begin()?;
    let archive = tokio::time::timeout(BODY_TIMEOUT, receive(&service, body, limit))
        .await
        .map_err(|_| ApiError::body_too_slow())??;
    require_caller(&service, &headers).await?;
    // Checked once more as the records are stored: unpacking can take minutes.
    service
        .restore_archive_holding(archive, credential(&headers), permit)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn receive(
    service: &Service,
    mut body: Body,
    limit: u64,
) -> Result<IncomingArchive, ApiError> {
    let mut archive = service.receive_archive(limit)?;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|error| ApiError::body_unreadable(&error))?;
        if let Ok(data) = frame.into_data() {
            archive.write(&data).await?;
        }
    }
    Ok(archive)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct HomeboxQuery {
    /// Make an item field for each column that has values and no field yet. With `false` those
    /// columns are left out, and a second import does not add them
    #[serde(default = "creates_fields")]
    #[param(default = true)]
    create_fields: bool,
}

fn creates_fields() -> bool {
    true
}

/// Import a CSV file of Homebox
///
/// Adds its items and locations, with the tags they need, or nothing when a row does not fit. An
/// item is skipped when one here has its reference already, so a file can be imported again. The
/// file has at most 16 MiB, 10,000 rows and 100,000 names of tags and locations. One export or
/// import runs at a time.
#[utoipa::path(
    post,
    path = "/import/homebox",
    params(HomeboxQuery),
    request_body(content = String, content_type = "text/csv"),
    responses((status = 200, description = "What was added", body = HomeboxImport), Problems)
)]
pub(super) async fn import_homebox(
    State(service): State<Service>,
    Extension(transfers): Extension<Transfers>,
    QueryParams(query): QueryParams<HomeboxQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<HomeboxImport>, ApiError> {
    // A form on another site cannot send this type.
    if !is_csv(&headers) {
        return Err(ApiError::rejected(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "the Content-Type must be text/csv".to_owned(),
        ));
    }
    if declared_length(&headers).is_some_and(|length| length > MAX_HOMEBOX_BYTES) {
        return Err(ApiError::upload_too_large(MAX_HOMEBOX_BYTES));
    }
    let permit = transfers.begin()?;
    let content = tokio::time::timeout(BODY_TIMEOUT, receive_whole(body, MAX_HOMEBOX_BYTES))
        .await
        .map_err(|_| ApiError::body_too_slow())??;
    require_caller(&service, &headers).await?;
    let read = tokio::task::spawn_blocking(move || (HomeboxFile::read(&content), permit));
    let (file, permit) = read
        .await
        .map_err(io::Error::from)
        .map_err(ServiceError::from)?;
    let file = file.map_err(|error| ServiceError::InvalidHomeboxFile(error.to_string()))?;
    let imported = service
        .import_homebox_holding(file, query.create_fields, permit)
        .await?;
    Ok(Json(imported))
}

fn is_csv(headers: &HeaderMap) -> bool {
    let content_type = headers.get(header::CONTENT_TYPE);
    let content_type = content_type.and_then(|value| value.to_str().ok());
    let essence = content_type.and_then(|value| value.split(';').next());
    essence.is_some_and(|essence| essence.trim().eq_ignore_ascii_case("text/csv"))
}
