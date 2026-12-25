use std::time::Duration;

use axum::Extension;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use http_body_util::BodyExt;

use super::attachments::FileContent;
use super::export::Transfers;
use super::extract::declared_length;
use super::gate::{credential, require_caller};
use super::problem::{ApiError, Problems};
use crate::service::{IncomingArchive, Service, ServiceError};

const BODY_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// The most bytes an archive can have, as sent and as unpacked.
#[derive(Clone, Copy)]
pub(super) struct MaxImportBytes(pub(super) u64);

/// Restore an exported archive
///
/// Only into an inventory without items, locations, tags, custom fields and attachments, and all
/// of it or nothing. An inventory that has the records of the archive already keeps them as they
/// are and gets the files put back, so a restore can be repeated and mends lost files. One export
/// or import runs at a time.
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
