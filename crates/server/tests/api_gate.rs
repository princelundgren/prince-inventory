//! Which caller each operation of the API takes.

mod common;

use std::time::Duration;

use common::{TEST_KEY, problem, serve};
use prince_inventory_core::{ApiKeyDraft, ItemDraft, Scope};
use prince_inventory_server::openapi_document;
use prince_inventory_server::service::Service;
use reqwest::{Client, Method, Response};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Level {
    Public,
    Read,
    Write,
    Manage,
    Admin,
}

use Level::{Admin, Manage, Public, Read, Write};

const OPERATIONS: [(&str, &str, Level); 80] = [
    ("get", "/api/v1/health", Public),
    ("get", "/api/v1/auth/session", Public),
    ("post", "/api/v1/auth/setup", Public),
    ("post", "/api/v1/auth/login", Public),
    ("post", "/api/v1/auth/join", Public),
    ("post", "/api/v1/auth/join/name", Public),
    ("post", "/api/v1/auth/login/passkey/start", Public),
    ("post", "/api/v1/auth/login/passkey", Public),
    ("post", "/api/v1/auth/logout", Admin),
    ("post", "/api/v1/auth/password", Admin),
    ("patch", "/api/v1/auth/me", Admin),
    ("get", "/api/v1/auth/me/filter-buttons", Admin),
    ("put", "/api/v1/auth/me/filter-buttons", Admin),
    ("get", "/api/v1/people", Admin),
    ("post", "/api/v1/people", Admin),
    ("post", "/api/v1/people/{id}/join-link", Admin),
    ("post", "/api/v1/people/{id}/remove", Admin),
    ("get", "/api/v1/api-keys", Admin),
    ("post", "/api/v1/api-keys", Admin),
    ("delete", "/api/v1/api-keys/{id}", Admin),
    ("get", "/api/v1/auth/codes", Admin),
    ("post", "/api/v1/auth/codes", Admin),
    ("post", "/api/v1/auth/codes/start", Admin),
    ("post", "/api/v1/auth/codes/recovery", Admin),
    ("post", "/api/v1/auth/codes/off", Admin),
    ("get", "/api/v1/auth/passkeys", Admin),
    ("post", "/api/v1/auth/passkeys", Admin),
    ("post", "/api/v1/auth/passkeys/start", Admin),
    ("delete", "/api/v1/auth/passkeys/{id}", Admin),
    ("get", "/api/v1/items", Read),
    ("post", "/api/v1/items", Write),
    ("get", "/api/v1/items/{id}", Read),
    ("get", "/api/v1/items/by-code/{code}", Read),
    ("patch", "/api/v1/items/{id}", Write),
    ("delete", "/api/v1/items/{id}", Write),
    ("post", "/api/v1/items/{id}/adjust", Write),
    ("get", "/api/v1/items/{id}/tags", Read),
    ("put", "/api/v1/items/{id}/tags/{tag_id}", Write),
    ("delete", "/api/v1/items/{id}/tags/{tag_id}", Write),
    ("get", "/api/v1/locations", Read),
    ("post", "/api/v1/locations", Write),
    ("get", "/api/v1/locations/tree", Read),
    ("get", "/api/v1/locations/{id}", Read),
    ("patch", "/api/v1/locations/{id}", Write),
    ("delete", "/api/v1/locations/{id}", Write),
    ("get", "/api/v1/items/{id}/attachments", Read),
    ("post", "/api/v1/items/{id}/attachments", Write),
    ("get", "/api/v1/locations/{id}/attachments", Read),
    ("post", "/api/v1/locations/{id}/attachments", Write),
    ("get", "/api/v1/attachments/{id}", Read),
    ("delete", "/api/v1/attachments/{id}", Write),
    ("get", "/api/v1/attachments/{id}/content", Read),
    ("get", "/api/v1/attachments/{id}/thumbnail", Read),
    ("get", "/api/v1/items/{id}/comments", Read),
    ("post", "/api/v1/items/{id}/comments", Write),
    ("get", "/api/v1/locations/{id}/comments", Read),
    ("post", "/api/v1/locations/{id}/comments", Write),
    ("get", "/api/v1/comments/{id}", Read),
    ("patch", "/api/v1/comments/{id}", Write),
    ("delete", "/api/v1/comments/{id}", Write),
    ("get", "/api/v1/fields/{entity_type}", Read),
    ("put", "/api/v1/fields/{entity_type}", Manage),
    ("post", "/api/v1/fields/presets", Manage),
    ("get", "/api/v1/fields/{entity_type}/{key}", Read),
    ("get", "/api/v1/fields/{entity_type}/{key}/values", Read),
    ("post", "/api/v1/fields/{entity_type}/{key}", Manage),
    ("put", "/api/v1/fields/{entity_type}/{key}", Manage),
    ("delete", "/api/v1/fields/{entity_type}/{key}", Manage),
    ("get", "/api/v1/pictures", Read),
    ("get", "/api/v1/search", Read),
    ("get", "/api/v1/tags", Read),
    ("get", "/api/v1/tags/counts", Read),
    ("get", "/api/v1/items/ranges", Read),
    ("post", "/api/v1/tags", Write),
    ("get", "/api/v1/tags/{id}", Read),
    ("patch", "/api/v1/tags/{id}", Write),
    ("delete", "/api/v1/tags/{id}", Write),
    ("post", "/api/v1/export", Read),
    ("put", "/api/v1/import/archive", Manage),
    ("post", "/api/v1/import/homebox", Manage),
];

fn document() -> Value {
    serde_json::to_value(openapi_document()).unwrap()
}

/// Every operation in the document, as method and path.
fn documented_operations() -> Vec<(String, String)> {
    let document = document();
    let paths = document["paths"].as_object().unwrap();
    paths
        .iter()
        .flat_map(|(path, operations)| {
            let methods = operations.as_object().unwrap().keys();
            methods.map(move |method| (method.clone(), path.clone()))
        })
        .collect()
}

/// The server's address, without `/api/v1`.
fn origin(base: &str) -> &str {
    base.strip_suffix("/api/v1").unwrap()
}

/// A request for an operation, with 1 for each parameter of its path.
fn request(http: &Client, base: &str, method: &str, path: &str) -> reqwest::RequestBuilder {
    let path = path
        .split('/')
        .map(|part| if part.starts_with('{') { "1" } else { part })
        .collect::<Vec<_>>()
        .join("/");
    let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
    http.request(method, format!("{}{path}", origin(base)))
}

async fn key(service: &Service, scope: Scope) -> String {
    let draft = ApiKeyDraft {
        name: scope.as_str().to_owned(),
        scope,
    };
    service.create_api_key(&draft).await.unwrap().token
}

async fn unauthenticated(response: Response) {
    assert_eq!(response.headers()["www-authenticate"], "Bearer");
    problem(response, 401, "unauthenticated").await;
}

#[tokio::test]
async fn every_operation_but_eight_needs_a_caller() {
    let (base, _service, _dir) = serve().await;
    let http = Client::new();
    let mut open = Vec::new();

    for (method, path) in documented_operations() {
        let response = request(&http, &base, &method, &path).send().await.unwrap();
        if response.status() == 401 {
            unauthenticated(response).await;
        } else {
            open.push(format!("{method} {path}"));
        }
    }

    open.sort_unstable();
    assert_eq!(
        open,
        [
            "get /api/v1/auth/session",
            "get /api/v1/health",
            "post /api/v1/auth/join",
            "post /api/v1/auth/join/name",
            "post /api/v1/auth/login",
            "post /api/v1/auth/login/passkey",
            "post /api/v1/auth/login/passkey/start",
            "post /api/v1/auth/setup",
        ]
    );
}

#[test]
fn the_table_lists_every_operation() {
    let mut listed: Vec<(String, String)> = OPERATIONS
        .iter()
        .map(|(method, path, _)| ((*method).to_owned(), (*path).to_owned()))
        .collect();
    let mut documented = documented_operations();
    listed.sort_unstable();
    documented.sort_unstable();

    assert_eq!(listed, documented);
}

#[tokio::test]
async fn each_operation_needs_its_scope() {
    let (base, service, _dir) = serve().await;
    let http = Client::new();
    let mut keys = Vec::new();
    for scope in [Scope::Read, Scope::Write, Scope::Manage] {
        keys.push((scope, key(&service, scope).await));
    }

    for (method, path, level) in OPERATIONS {
        if level == Public {
            continue;
        }
        for (scope, key) in &keys {
            let allowed = match level {
                Read => true,
                Write => *scope >= Scope::Write,
                Manage => *scope >= Scope::Manage,
                Public | Admin => false,
            };
            let response = request(&http, &base, method, path).bearer_auth(key);
            let response = response.send().await.unwrap();
            let status = response.status();
            if allowed {
                assert!(status != 401 && status != 403, "{method} {path}: {status}");
            } else {
                problem(response, 403, "insufficient_scope").await;
            }
        }
        service.set_first_password(common::PASSWORD).await.unwrap();
        let session = service.start_session().await.unwrap();
        let response =
            request(&http, &base, method, path).header("cookie", format!("pinv_session={session}"));
        let status = response.send().await.unwrap().status();
        assert!(status != 401 && status != 403, "{method} {path}: {status}");
    }
}

#[test]
fn the_document_says_how_each_operation_is_signed_in_to() {
    let document = document();
    let schemes = &document["components"]["securitySchemes"];
    assert_eq!(
        schemes["session"],
        json!({"type": "apiKey", "in": "cookie", "name": "pinv_session"})
    );
    assert_eq!(
        schemes["api_key"],
        json!({"type": "http", "scheme": "bearer"})
    );

    for (method, path, level) in OPERATIONS {
        let security = &document["paths"][path][method]["security"];
        let session = json!({"session": []});
        let expected = match level {
            Public => Value::Null,
            Admin => json!([session]),
            Read => json!([session, {"api_key": ["read"]}]),
            Write => json!([session, {"api_key": ["write"]}]),
            Manage => json!([session, {"api_key": ["manage"]}]),
        };
        assert_eq!(security, &expected, "{method} {path}");
    }
}

#[tokio::test]
async fn unknown_paths_and_methods_are_closed() {
    let (base, _service, _dir) = serve().await;
    let origin = origin(&base);
    let (anyone, keyed) = (Client::new(), common::http());

    for path in [
        "/api",
        "/api/",
        "/api/v1/nothing",
        "/api/v1/items/1/nothing",
    ] {
        let url = format!("{origin}{path}");
        for method in [Method::GET, Method::POST] {
            let refused = anyone.request(method.clone(), &url).send().await.unwrap();
            unauthenticated(refused).await;
            let unknown = keyed.request(method, &url).send().await.unwrap();
            problem(unknown, 404, "not_found").await;
        }
    }
    let url = format!("{base}/health");
    unauthenticated(anyone.delete(&url).send().await.unwrap()).await;
    let refused = keyed.delete(&url).send().await.unwrap();
    assert_eq!(refused.headers()["allow"], "GET,HEAD");
    problem(refused, 405, "method_not_allowed").await;
}

#[tokio::test]
async fn a_refused_upload_is_not_read_and_takes_no_slot() {
    let (base, service, _dir) = serve().await;
    service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let address = origin(&base).strip_prefix("http://").unwrap();
    let head = "POST /api/v1/items/1/attachments?filename=a HTTP/1.1\r\nHost: localhost\r\n\
                Content-Length: 5\r\n\r\n";
    // Kept open, so that a slot taken by one of them would stay taken.
    let mut held = Vec::new();

    for _ in 0..5 {
        let mut connection = TcpStream::connect(address).await.unwrap();
        connection.write_all(head.as_bytes()).await.unwrap();
        let mut lines = BufReader::new(connection).lines();
        let status = tokio::time::timeout(Duration::from_secs(2), lines.next_line());
        let status = status.await.expect("an answer").unwrap().unwrap();
        assert_eq!(status, "HTTP/1.1 401 Unauthorized");
        held.push(lines);
    }

    let upload = common::http().post(format!("{base}/items/1/attachments?filename=a"));
    assert_eq!(upload.body("abc").send().await.unwrap().status(), 201);
}

#[tokio::test]
async fn a_bearer_key_is_judged_alone() {
    let (base, service, _dir) = serve().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();
    let read = key(&service, Scope::Read).await;
    let cookie = format!("pinv_session={session}");
    let http = Client::new();
    let items = || http.get(format!("{base}/items")).header("cookie", &cookie);

    for bearer in ["Bearer wrong", "bearer wrong", "Bearer", "Bearer "] {
        let refused = items().header("authorization", bearer).send();
        unauthenticated(refused.await.unwrap()).await;
    }
    let with_key = http
        .post(format!("{base}/tags"))
        .header("cookie", &cookie)
        .bearer_auth(&read)
        .json(&json!({"name": "wood"}));
    problem(with_key.send().await.unwrap(), 403, "insufficient_scope").await;
    let lower_case = http.get(format!("{base}/items"));
    let lower_case = lower_case.header("authorization", format!("bearer {TEST_KEY}"));
    assert_eq!(lower_case.send().await.unwrap().status(), 200);
    let basic = items().header("authorization", "Basic dXNlcjpwYXNz");
    assert_eq!(basic.send().await.unwrap().status(), 200);
    let after_basic = http
        .get(format!("{base}/items"))
        .header("authorization", "Basic dXNlcjpwYXNz")
        .bearer_auth(TEST_KEY);
    assert_eq!(after_basic.send().await.unwrap().status(), 200);
    let among_others = http
        .get(format!("{base}/items"))
        .header("cookie", format!("first=1; {cookie}; last=2"));
    assert_eq!(among_others.send().await.unwrap().status(), 200);
}

#[tokio::test]
async fn health_answers_whatever_the_credentials() {
    let (base, _service, _dir) = serve().await;

    let response = Client::new()
        .get(format!("{base}/health"))
        .bearer_auth("wrong")
        .header("cookie", "pinv_session=wrong")
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
}
