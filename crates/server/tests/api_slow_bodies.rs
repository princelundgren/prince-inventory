//! JSON bodies that do not arrive, driven without sockets.

mod common;

use std::convert::Infallible;
use std::task::Poll;
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::http::{Request, StatusCode, header};
use common::{TEST_KEY, service};
use futures_util::stream;
use prince_inventory_core::ProblemDetails;
use prince_inventory_server::{ServerOptions, build_router};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tower::ServiceExt;

/// Posts JSON that never comes to `path`, and expects to be refused after a minute.
async fn refuses_a_body_that_never_comes(path: &str) {
    let (service, _dir) = service().await;
    let router = build_router(service, ServerOptions::default());
    let (reading, read) = oneshot::channel();
    let mut reading = Some(reading);
    let never = stream::poll_fn(move |_| {
        reading.take().map(|reading| reading.send(()));
        Poll::<Option<Result<Bytes, Infallible>>>::Pending
    });
    let request = Request::post(format!("/api/v1/{path}"))
        .header(header::HOST, "localhost")
        .header(header::AUTHORIZATION, format!("Bearer {TEST_KEY}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from_stream(never))
        .unwrap();
    let started = Instant::now();
    let refused = tokio::spawn(router.oneshot(request));

    // Paused any sooner, the clock would also run past the database's time limits.
    read.await.unwrap();
    tokio::time::pause();

    let response = tokio::time::timeout(Duration::from_secs(65), refused)
        .await
        .expect("the request should be refused")
        .unwrap()
        .unwrap();
    assert!(started.elapsed() >= Duration::from_secs(60));
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    let type_header = &response.headers()[header::CONTENT_TYPE];
    assert_eq!(type_header, "application/problem+json");
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let problem: ProblemDetails = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem.code, "request_timeout");
}

#[tokio::test]
async fn a_json_body_not_received_within_a_minute_is_refused() {
    refuses_a_body_that_never_comes("tags").await;
}

#[tokio::test]
async fn an_mcp_body_not_received_within_a_minute_is_refused() {
    refuses_a_body_that_never_comes("mcp").await;
}

#[tokio::test]
async fn a_sign_in_body_not_received_within_a_minute_is_refused() {
    refuses_a_body_that_never_comes("auth/login").await;
}
