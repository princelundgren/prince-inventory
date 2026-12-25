use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use axum::Extension;
use axum::body::Body;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::io::{AsyncRead, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};
use tokio::time::{Instant, sleep_until, timeout_at};
use tokio_util::io::ReaderStream;
use utoipa::{IntoParams, ToSchema};

use super::attachments::FileContent;
use super::extract::QueryParams;
use super::problem::{ApiError, Problems};
use crate::service::{Export, Service, ServiceError};

/// From the request to the last byte of the answer.
const TIME_LIMIT: Duration = Duration::from_secs(60 * 60);
const CHUNK_BYTES: usize = 64 * 1024;

/// Lets one export or import run at a time.
#[derive(Clone)]
pub(super) struct Transfers(Arc<Semaphore>);

impl Transfers {
    pub(super) fn new() -> Self {
        Self(Arc::new(Semaphore::new(1)))
    }

    /// Others are refused until the permit is dropped.
    pub(super) fn begin(self) -> Result<OwnedSemaphorePermit, ApiError> {
        let permit = self.0.try_acquire_owned();
        permit.map_err(|_| ApiError::transfer_running())
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
enum ExportFormat {
    /// Everything, to restore from
    Archive,
    /// The archive's `inventory.json` alone
    Json,
    /// One row for each item, for a spreadsheet and not to restore from
    Csv,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct ExportQuery {
    #[param(inline)]
    format: ExportFormat,
}

/// Export the inventory
///
/// The answer starts once the whole export is written. One export or import runs at a time, and an
/// export for at most an hour, until its answer is sent.
#[utoipa::path(
    post,
    path = "/export",
    params(ExportQuery),
    responses(
        (
            status = 200,
            description = "The file, named in `Content-Disposition`",
            content(
                (FileContent = "application/gzip"),
                (Object = "application/json"),
                (String = "text/csv")
            )
        ),
        Problems
    )
)]
pub(super) async fn export(
    State(service): State<Service>,
    Extension(transfers): Extension<Transfers>,
    QueryParams(query): QueryParams<ExportQuery>,
) -> Result<Response, ApiError> {
    let deadline = Instant::now() + TIME_LIMIT;
    let permit = transfers.begin()?;
    let date = service.today().await?;
    let (content_type, extension) = match query.format {
        ExportFormat::Archive => ("application/gzip", "tar.gz"),
        ExportFormat::Json => ("application/json", "json"),
        ExportFormat::Csv => ("text/csv; charset=utf-8", "csv"),
    };
    let work = async {
        match query.format {
            ExportFormat::Archive => service.export_archive_holding(permit).await,
            ExportFormat::Json => service.export_inventory_holding(permit).await,
            ExportFormat::Csv => service.export_csv_holding(permit).await,
        }
    };
    let (export, permit) = timeout_at(deadline, work).await.map_err(|_| {
        ServiceError::Storage(io::Error::new(
            io::ErrorKind::TimedOut,
            "the export took more than an hour",
        ))
    })??;
    let headers = [
        (header::CONTENT_TYPE, content_type.to_owned()),
        (header::CONTENT_LENGTH, export.size_bytes().to_string()),
        (
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"prince-inventory-{date}.{extension}\""),
        ),
    ];
    let download = Download::until(deadline, export, permit);
    let body = Body::from_stream(ReaderStream::with_capacity(download, CHUNK_BYTES));
    Ok((headers, body).into_response())
}

struct Held {
    export: Option<(Export, OwnedSemaphorePermit)>,
    /// Waits for the disk. A file that is dropped meanwhile would not wake it.
    reader: Option<Waker>,
}

/// The body of an answer: it has the export and its permit until it is dropped, or until the
/// deadline, when reading it fails.
struct Download {
    held: Arc<Mutex<Held>>,
    /// Dropped with the body, which ends the wait for the deadline.
    _dropped: oneshot::Sender<()>,
}

impl Download {
    fn until(deadline: Instant, export: Export, permit: OwnedSemaphorePermit) -> Self {
        let held = Arc::new(Mutex::new(Held {
            export: Some((export, permit)),
            reader: None,
        }));
        let (sender, dropped) = oneshot::channel();
        let expiring = Arc::clone(&held);
        // A task, since nothing reads the body of a client that takes it very slowly.
        tokio::spawn(async move {
            tokio::select! {
                () = sleep_until(deadline) => {
                    let reader = {
                        let mut held = expiring.lock().unwrap_or_else(PoisonError::into_inner);
                        held.export = None;
                        held.reader.take()
                    };
                    if let Some(reader) = reader {
                        reader.wake();
                    }
                }
                _ = dropped => {}
            }
        });
        Self {
            held,
            _dropped: sender,
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        // Here and now, so that the next export can start once this body is gone.
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .export = None;
    }
}

impl AsyncRead for Download {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((export, _)) = &mut held.export else {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        };
        let read = Pin::new(export).poll_read(cx, buffer);
        held.reader = read.is_pending().then(|| cx.waker().clone());
        read
    }
}
