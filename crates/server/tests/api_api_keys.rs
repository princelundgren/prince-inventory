//! Managing API keys over HTTP.

mod common;

use std::time::Duration;

use common::{PASSWORD, TEST_KEY, problem, serve};
use prince_inventory_server::service::Service;
use reqwest::{Client, header};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::Instant;

/// The server, and a client signed in as the admin.
async fn signed_in() -> (String, Client, Service, TempDir) {
    let (base, service, dir) = serve().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();
    let cookie = format!("pinv_session={session}").parse().unwrap();
    let headers = header::HeaderMap::from_iter([(header::COOKIE, cookie)]);
    let admin = Client::builder().default_headers(headers).build().unwrap();
    (base, admin, service, dir)
}

#[tokio::test]
async fn a_key_is_shown_once_used_and_revoked() {
    let (base, admin, _service, _dir) = signed_in().await;
    let draft = json!({"name": "tablet", "scope": "read", "password": PASSWORD});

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
    let draft = json!({"name": "tablet", "scope": "write", "password": PASSWORD});
    let create = || admin.post(format!("{base}/api-keys")).json(&draft);
    assert_eq!(create().send().await.unwrap().status(), 201);

    problem(create().send().await.unwrap(), 409, "conflict").await;
}

#[tokio::test]
async fn a_manage_key_cannot_manage_keys() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();
    let draft = json!({"name": "another", "scope": "read", "password": PASSWORD});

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

#[tokio::test]
async fn a_session_without_the_password_creates_no_key() {
    let (base, admin, service, _dir) = signed_in().await;
    let create = |body: &Value| admin.post(format!("{base}/api-keys")).json(body).send();

    let without = json!({"name": "intruder", "scope": "manage"});
    problem(create(&without).await.unwrap(), 422, "validation").await;
    let wrong = json!({"name": "intruder", "scope": "manage", "password": "incorrect horse"});
    let started = Instant::now();
    problem(create(&wrong).await.unwrap(), 401, "wrong_password").await;

    assert!(started.elapsed() >= Duration::from_secs(1));
    assert_eq!(service.list_api_keys().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_key_request_is_small_and_is_not_quoted() {
    let (base, admin, _service, _dir) = signed_in().await;
    let create = |body: Value| admin.post(format!("{base}/api-keys")).json(&body).send();

    let long = "a".repeat(9000);
    let large = json!({"name": "tablet", "scope": "read", "password": long});
    problem(create(large).await.unwrap(), 413, "payload_too_large").await;
    let odd = json!({"name": "tablet", "scope": "read", "password": [PASSWORD]});
    let refused = create(odd).await.unwrap();

    assert_eq!(refused.status(), 422);
    let said = refused.text().await.unwrap();
    assert!(!said.contains(PASSWORD), "{said}");
}

/// A session ended while its request waits for the turn gets no answer about the password, so
/// a thief cannot go on guessing with it.
#[tokio::test]
async fn a_session_ended_while_waiting_for_the_turn_tests_no_password() {
    let (base, service, _dir) = serve().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();
    // Holds the turn for a second.
    let wrong = json!({"password": "incorrect horse"});
    let guess = tokio::spawn(
        Client::new()
            .post(format!("{base}/auth/login"))
            .json(&wrong)
            .send(),
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    let draft = json!({"name": "intruder", "scope": "manage", "password": "incorrect horse"});
    let queued = tokio::spawn(
        Client::new()
            .post(format!("{base}/api-keys"))
            .header("cookie", format!("pinv_session={session}"))
            .json(&draft)
            .send(),
    );
    tokio::time::sleep(Duration::from_millis(200)).await;

    service.end_session(&session).await.unwrap();

    problem(queued.await.unwrap().unwrap(), 401, "unauthenticated").await;
    guess.await.unwrap().unwrap();
}
