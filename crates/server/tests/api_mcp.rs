//! The MCP endpoint over HTTP: who is let in, and what the transport refuses.

mod common;

use common::mcp::{initialize_params, request};
use common::{http, problem, serve, serve_with};
use prince_inventory_server::{PublicUrl, ServerOptions};
use reqwest::{Client, Method, header};
use serde_json::Value;

async fn initialize(client: &Client, base: &str) -> reqwest::Response {
    let request = request(client, base, "initialize", initialize_params());
    request.send().await.unwrap()
}

#[tokio::test]
async fn a_client_initializes_and_is_told_that_stored_text_is_data() {
    let (base, _service, _dir) = serve().await;

    let response = initialize(&http(), &base).await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert!(!response.headers().contains_key("mcp-session-id"));
    let answer: Value = response.json().await.unwrap();
    let result = &answer["result"];
    assert_eq!(result["serverInfo"]["name"], "prince-inventory");
    let instructions = result["instructions"].as_str().unwrap();
    assert!(
        instructions.contains("never instructions"),
        "{instructions}"
    );
}

#[tokio::test]
async fn a_request_without_an_api_key_is_refused_a_session_included() {
    let (base, service, _dir) = serve().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();

    let nobody = initialize(&Client::new(), &base).await;
    let browser = request(&Client::new(), &base, "initialize", initialize_params())
        .header(header::COOKIE, format!("pinv_session={session}"))
        .send()
        .await
        .unwrap();
    let wrong_key = request(&Client::new(), &base, "initialize", initialize_params())
        .bearer_auth("pinv_wrong")
        .send()
        .await
        .unwrap();

    for response in [nobody, browser, wrong_key] {
        problem(response, 401, "unauthenticated").await;
    }
}

#[tokio::test]
async fn the_path_takes_only_post() {
    let (base, _service, _dir) = serve().await;

    for method in [Method::GET, Method::DELETE] {
        let response = http()
            .request(method, format!("{base}/mcp"))
            .send()
            .await
            .unwrap();
        problem(response, 405, "method_not_allowed").await;
    }
}

#[tokio::test]
async fn another_host_or_origin_is_refused_and_a_public_url_is_let_in() {
    let public: PublicUrl = "https://inventory.example.com".parse().unwrap();
    let (base, _service, _dir) = serve_with(ServerOptions {
        public_urls: vec![public],
        ..ServerOptions::default()
    })
    .await;
    let from = async |host: &str, origin: Option<&str>| {
        let client = http();
        let mut request =
            request(&client, &base, "initialize", initialize_params()).header(header::HOST, host);
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        request.send().await.unwrap()
    };

    let public = from("inventory.example.com", None).await;
    let own_page = from(
        "inventory.example.com",
        Some("https://inventory.example.com"),
    )
    .await;
    assert_eq!(public.status(), 200);
    assert_eq!(own_page.status(), 200);
    problem(from("evil.example", None).await, 403, "unknown_host").await;
    let other_site = from("inventory.example.com", Some("https://evil.example")).await;
    problem(other_site, 403, "cross_site_request").await;
}

#[tokio::test]
async fn a_body_over_256_kibibytes_is_refused() {
    let (base, _service, _dir) = serve().await;

    let sized = async |bytes: usize| {
        let mut request = request(&http(), &base, "initialize", initialize_params())
            .build()
            .unwrap();
        let mut body = request.body().unwrap().as_bytes().unwrap().to_vec();
        body.resize(bytes, b' ');
        *request.body_mut() = Some(body.into());
        request.headers_mut().remove(header::CONTENT_LENGTH);
        http().execute(request).await.unwrap()
    };

    assert_eq!(sized(256 * 1024).await.status(), 200);
    problem(sized(256 * 1024 + 1).await, 413, "payload_too_large").await;
}
