//! What bounds uploads in time and number, driven without sockets.

mod common;

use std::convert::Infallible;
use std::task::Poll;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Request, StatusCode, header};
use common::{TEST_KEY, service};
use futures_util::{StreamExt, stream};
use prince_inventory_core::{AttachmentTarget, ItemDraft, PageRequest};
use prince_inventory_server::service::Service;
use prince_inventory_server::{ServerOptions, build_router};
use tempfile::TempDir;
use tokio::sync::oneshot;
use tokio::time::Instant;
use tower::ServiceExt;

/// A router whose database has one item, with id 1.
async fn router() -> (Router, Service, TempDir) {
    let (service, dir) = service().await;
    service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let router = build_router(service.clone(), ServerOptions::default());
    (router, service, dir)
}

fn upload(body: impl Into<Body>) -> Request<Body> {
    Request::post("/api/v1/items/1/attachments?filename=a")
        .header(header::HOST, "localhost")
        .header(header::AUTHORIZATION, format!("Bearer {TEST_KEY}"))
        .body(body.into())
        .unwrap()
}

async fn stored(service: &Service) -> i64 {
    let target = AttachmentTarget::Item(prince_inventory_core::ItemId(1));
    let page = service.list_attachments(target, PageRequest::default());
    page.await.unwrap().total
}

#[tokio::test]
async fn a_body_not_received_within_five_minutes_is_refused() {
    let (router, _service, _dir) = router().await;
    let (reading, read) = oneshot::channel();
    let mut reading = Some(reading);
    let never = stream::poll_fn(move |_| {
        reading.take().map(|reading| reading.send(()));
        Poll::<Option<Result<Bytes, Infallible>>>::Pending
    });
    let started = Instant::now();
    let refused = tokio::spawn(router.oneshot(upload(Body::from_stream(never))));

    // Paused any sooner, the clock would also run past the database's time limits.
    read.await.unwrap();
    tokio::time::pause();

    let response = refused.await.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert!(started.elapsed() >= Duration::from_secs(5 * 60));
}

/// A one-part body, and a signal that it has been read to its end.
fn watched(content: &'static str) -> (Body, oneshot::Receiver<()>) {
    let (end, ended) = oneshot::channel();
    let mut end = Some(end);
    let last = stream::poll_fn(move |_| {
        end.take().map(|end| end.send(()));
        Poll::Ready(None)
    });
    let content = Ok::<_, Infallible>(Bytes::from(content));
    (
        Body::from_stream(stream::iter([content]).chain(last)),
        ended,
    )
}

/// Holds the database's write lock, so an upload stops short of recording its attachment.
async fn hold_writes(dir: &TempDir) -> sqlx::Transaction<'static, sqlx::Sqlite> {
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = prince_inventory_server::db::connect_sqlite(&url).await;
    pool.unwrap().begin_with("BEGIN IMMEDIATE").await.unwrap()
}

#[tokio::test]
async fn the_time_limit_does_not_cover_storing_a_received_body() {
    let (router, _service, dir) = router().await;
    let held = hold_writes(&dir).await;
    let (body, received) = watched("abc");
    let upload = tokio::spawn(router.oneshot(upload(body)));
    handed_over(received).await;

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(10 * 60)).await;
    tokio::time::resume();
    held.rollback().await.unwrap();

    let response = upload.await.unwrap().unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
}

/// Waits until a body read to its end is with the storing task. Nothing tells of that, and it
/// follows a last look at the caller in the database, whose time limits a paused clock runs past.
async fn handed_over(received: oneshot::Receiver<()>) {
    received.await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
}

/// Drops the request, as a disconnect would, once its bytes are with the storing task.
async fn abandon_once_received(router: Router, content: &'static str) {
    let (body, received) = watched(content);
    tokio::select! {
        _ = router.oneshot(upload(body)) => panic!("answered while writes are held"),
        () = handed_over(received) => {}
    }
}

#[tokio::test]
async fn an_abandoned_upload_keeps_its_place_until_its_bytes_are_dropped() {
    let (router, service, dir) = router().await;
    let held = hold_writes(&dir).await;
    for content in ["a", "b", "c", "d"] {
        abandon_once_received(router.clone(), content).await;
    }

    let never = stream::pending::<Result<Bytes, Infallible>>();
    let fifth = router.clone().oneshot(upload(Body::from_stream(never)));
    let refused = tokio::time::timeout(Duration::from_secs(5), fifth)
        .await
        .expect("the fifth upload should be refused before its body is read")
        .unwrap();

    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(refused.headers().contains_key(header::RETRY_AFTER));
    held.rollback().await.unwrap();
    let accepted = async {
        loop {
            let response = router.clone().oneshot(upload("e")).await.unwrap();
            if response.status() == StatusCode::CREATED {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), accepted)
        .await
        .expect("the places should be free again");
    let all_stored = async {
        while stored(&service).await < 5 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), all_stored)
        .await
        .expect("the abandoned uploads should be recorded");
}
