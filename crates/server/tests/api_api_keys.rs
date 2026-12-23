//! Managing API keys over HTTP.

mod common;

use common::{TEST_KEY, problem, serve};
use prince_inventory_server::service::Service;
use reqwest::{Client, header};
use serde_json::{Value, json};
use tempfile::TempDir;

/// The server, and a client signed in as the admin.
async fn signed_in() -> (String, Client, Service, TempDir) {
    let (base, service, dir) = serve().await;
    let session = service.start_session().await.unwrap();
    let cookie = format!("pinv_session={session}").parse().unwrap();
    let headers = header::HeaderMap::from_iter([(header::COOKIE, cookie)]);
    let admin = Client::builder().default_headers(headers).build().unwrap();
    (base, admin, service, dir)
}

#[tokio::test]
async fn a_key_is_shown_once_used_and_revoked() {
    let (base, admin, _service, _dir) = signed_in().await;
    let draft = json!({"name": "tablet", "scope": "read"});

    let created = admin.post(format!("{base}/api-keys")).json(&draft).send();
    let created = created.await.unwrap();

    assert_eq!(created.status(), 201);
    let location = created.headers()["location"].to_str().unwrap().to_owned();
    let created: Value = created.json().await.unwrap();
    let (id, token) = (&created["key"]["id"], created["token"].as_str().unwrap());
    assert_eq!(location, format!("/api/v1/api-keys/{id}"));
    assert!(token.starts_with("pinv_"));

    let listed = admin.get(format!("{base}/api-keys")).send().await.unwrap();
    let listed = listed.text().await.unwrap();
    assert!(!listed.contains(token), "{listed}");
    let listed: Vec<Value> = serde_json::from_str(&listed).unwrap();
    assert!(listed.contains(&created["key"]), "{listed:?}");

    let items = || {
        Client::new()
            .get(format!("{base}/items"))
            .bearer_auth(token)
    };
    assert_eq!(items().send().await.unwrap().status(), 200);
    let revoke = admin.delete(format!("{base}/api-keys/{id}")).send();
    assert_eq!(revoke.await.unwrap().status(), 204);
    problem(items().send().await.unwrap(), 401, "unauthenticated").await;
    let again = admin.delete(format!("{base}/api-keys/{id}")).send();
    problem(again.await.unwrap(), 404, "not_found").await;
}

#[tokio::test]
async fn a_name_is_used_once() {
    let (base, admin, _service, _dir) = signed_in().await;
    let draft = json!({"name": "tablet", "scope": "write"});
    let create = || admin.post(format!("{base}/api-keys")).json(&draft);
    assert_eq!(create().send().await.unwrap().status(), 201);

    problem(create().send().await.unwrap(), 409, "conflict").await;
}

#[tokio::test]
async fn a_manage_key_cannot_manage_keys() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();
    let draft = json!({"name": "another", "scope": "read"});

    for request in [
        http.get(format!("{base}/api-keys")),
        http.post(format!("{base}/api-keys")).json(&draft),
        http.delete(format!("{base}/api-keys/1")),
    ] {
        let refused = request.send().await.unwrap();
        problem(refused, 403, "insufficient_scope").await;
    }

    let still = Client::new()
        .get(format!("{base}/items"))
        .bearer_auth(TEST_KEY);
    assert_eq!(still.send().await.unwrap().status(), 200);
}
