//! Every client method against the real router.

mod common;

use axum::Router;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use common::serve;
use prince_inventory_client::{ClientError, InventoryClient};
use prince_inventory_server::service::Service;
use tempfile::TempDir;
use tokio::net::TcpListener;

async fn client() -> (InventoryClient, Service, TempDir) {
    let (base, service, dir) = serve().await;
    let base = base.strip_suffix("/api/v1").unwrap();
    (InventoryClient::new(base, None).unwrap(), service, dir)
}

#[tokio::test]
async fn health_answers() {
    let (client, _service, _dir) = client().await;

    assert_eq!(client.health().await.unwrap().status, "ok");
}

/// A client of a server that gives every request the same answer.
async fn client_answered(status: StatusCode, headers: HeaderMap, body: String) -> InventoryClient {
    let answer = move || std::future::ready((status, headers.clone(), body.clone()));
    let router = Router::new().fallback(answer);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    InventoryClient::new(url, None).unwrap()
}

#[tokio::test]
async fn an_error_is_a_problem_when_it_says_so_and_parses() {
    let problem = serde_json::json!({
        "type": "about:blank",
        "title": "Conflict",
        "status": 409,
        "detail": "taken",
        "code": "conflict",
    })
    .to_string();
    let problem = problem.as_str();

    for (content_type, body, is_problem) in [
        ("application/problem+json; charset=utf-8", problem, true),
        ("Application/Problem+JSON", problem, true),
        ("application/json", problem, false),
        ("application/problem+json", "{", false),
    ] {
        let headers =
            HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static(content_type))]);
        let client = client_answered(StatusCode::CONFLICT, headers, body.to_owned()).await;

        let error = client.health().await.unwrap_err();

        match error {
            ClientError::Problem { problem, .. } if is_problem => {
                assert_eq!(problem.code, "conflict", "{content_type}");
            }
            ClientError::UnexpectedStatus { body: raw, .. } if !is_problem => {
                assert_eq!(raw, body, "{content_type}");
            }
            other => panic!("{content_type}: {other}"),
        }
    }
}

#[tokio::test]
async fn only_the_start_of_a_huge_error_body_is_read() {
    let status = StatusCode::BAD_GATEWAY;
    let client = client_answered(status, HeaderMap::new(), "x".repeat(1024 * 1024)).await;

    let error = client.health().await.unwrap_err();

    let ClientError::UnexpectedStatus { status: 502, body } = error else {
        panic!("{error}");
    };
    assert_eq!(body.len(), 64 * 1024);
}
