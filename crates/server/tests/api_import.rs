mod common;

use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{Request, header};
use common::archive::{inventory, read, temporary_files};
use common::{HeldRequest, TEST_KEY, problem, serve, serve_with, service};
use futures_util::stream;
use http_body::Frame;
use http_body_util::StreamBody;
use prince_inventory_core::{ItemDraft, PageRequest};
use prince_inventory_server::service::{Service, reset_password};
use prince_inventory_server::{ServerOptions, build_router};
use tempfile::TempDir;
use tower::ServiceExt;

async fn put(base: &str, archive: impl Into<reqwest::Body>) -> reqwest::Response {
    let request = common::http().put(format!("{base}/import/archive"));
    let request = request.header("content-type", "application/gzip");
    request.body(archive).send().await.unwrap()
}

async fn archive() -> Vec<u8> {
    let (service, _dir) = inventory().await;
    read(service.export_archive().await.unwrap()).await
}

async fn items(service: &Service) -> i64 {
    let filter = Default::default();
    let items = service.list_items(&filter, PageRequest::default());
    items.await.unwrap().total
}

/// Waits until the server has let go of what a request left.
async fn no_temporary_files(dir: &TempDir) {
    let gone = async {
        while temporary_files(dir) > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let gone = tokio::time::timeout(Duration::from_secs(10), gone).await;
    gone.expect("the temporary files to go");
}

#[tokio::test]
async fn an_exported_archive_is_restored_and_can_be_sent_again() {
    let archive = archive().await;
    let (base, service, dir) = serve().await;

    for _ in 0..2 {
        assert_eq!(put(&base, archive.clone()).await.status(), 204);
        assert_eq!(read(service.export_archive().await.unwrap()).await, archive);
        assert_eq!(temporary_files(&dir), 0);
    }

    service.create_item(&ItemDraft::new("new")).await.unwrap();
    problem(put(&base, archive).await, 409, "inventory_not_empty").await;
}

#[tokio::test]
async fn what_is_no_archive_is_refused_with_the_reason() {
    let (base, _service, dir) = serve().await;

    let refused = problem(put(&base, "hello").await, 422, "invalid_archive").await;

    assert!(refused.detail.starts_with("the archive: it cannot be read"));
    assert_eq!(temporary_files(&dir), 0);
}

#[tokio::test]
async fn an_archive_over_the_limit_is_refused_whether_or_not_it_says_its_size() {
    let archive = archive().await;
    let options = ServerOptions {
        max_import_bytes: archive.len() as u64 - 1,
        ..ServerOptions::default()
    };
    let (base, service, dir) = serve_with(options).await;
    let part = |part| Ok::<_, String>(Frame::data(Bytes::copy_from_slice(part)));
    let parts: Vec<_> = archive.chunks(100).map(part).collect();
    let parts = StreamBody::new(stream::iter(parts));

    for body in [archive.into(), reqwest::Body::wrap(parts)] {
        problem(put(&base, body).await, 413, "payload_too_large").await;
    }

    assert_eq!(items(&service).await, 0);
    assert_eq!(temporary_files(&dir), 0);
}

#[tokio::test]
async fn an_archive_from_another_site_is_refused() {
    let (base, service, _dir) = serve().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();

    let request = reqwest::Client::new()
        .put(format!("{base}/import/archive"))
        .header("cookie", format!("pinv_session={session}"))
        .header("sec-fetch-site", "cross-site")
        .body(archive().await);

    problem(request.send().await.unwrap(), 403, "cross_site_request").await;
    assert_eq!(items(&service).await, 0);
}

/// An import whose body the server waits for.
async fn held(base: &str, credential: &str) -> HeldRequest {
    HeldRequest::open(base, "PUT", "import/archive", credential, "archive").await
}

#[tokio::test]
async fn no_export_or_import_starts_until_the_import_has_ended() {
    let (base, _service, dir) = serve().await;
    let key = format!("Authorization: Bearer {TEST_KEY}\r\n");
    let held = held(&base, &key).await;
    let export = || {
        common::http()
            .post(format!("{base}/export?format=json"))
            .send()
    };

    problem(export().await.unwrap(), 503, "busy").await;
    problem(put(&base, "x").await, 503, "busy").await;
    assert_eq!(temporary_files(&dir), 1);
    drop(held);

    no_temporary_files(&dir).await;
    assert_eq!(export().await.unwrap().status(), 200);
}

#[tokio::test]
async fn an_import_whose_session_was_reset_while_held_open_is_not_unpacked() {
    let (base, service, dir) = serve().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();
    let held = held(&base, &format!("Cookie: pinv_session={session}\r\n")).await;

    let pool = common::archive::database(&dir).await;
    reset_password(&pool, None, "a new admin password")
        .await
        .unwrap();

    assert_eq!(held.send_body().await, "HTTP/1.1 401 Unauthorized");
    assert_eq!(temporary_files(&dir), 0);
}

#[tokio::test]
async fn an_archive_that_does_not_arrive_within_the_hour_is_given_up() {
    let (service, dir) = service().await;
    let router = build_router(service, ServerOptions::default());
    let request = Request::put("/api/v1/import/archive")
        .header(header::HOST, "localhost")
        .header(header::AUTHORIZATION, format!("Bearer {TEST_KEY}"))
        .body(Body::from_stream(
            stream::pending::<Result<Vec<u8>, String>>(),
        ))
        .unwrap();
    let answer = tokio::spawn(router.oneshot(request));
    let started = async {
        while temporary_files(&dir) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let started = tokio::time::timeout(Duration::from_secs(10), started).await;
    started.expect("the import to start");

    // Paused any sooner, the clock would also run past the database's time limits.
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(59 * 60)).await;
    assert!(!answer.is_finished());
    tokio::time::sleep(Duration::from_secs(61)).await;
    tokio::time::resume();

    assert_eq!(answer.await.unwrap().unwrap().status(), 408);
    assert_eq!(temporary_files(&dir), 0);
}
