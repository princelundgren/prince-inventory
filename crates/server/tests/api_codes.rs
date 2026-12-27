//! Codes from an authenticator app over HTTP: signing in with them, and managing them.

#[path = "common/codes.rs"]
mod codes;
mod common;

use std::time::Duration;

use codes::{SECRET, app_code, turn_codes_on, wrong_code};
use common::{PASSWORD, problem, serve};
use prince_inventory_server::service::Service;
use reqwest::{Client, Response};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::Instant;

const RECOVERY: &str = "ABCDEFGHIJKLMNOP";

/// A server whose password is [`PASSWORD`], with codes on.
async fn codes_on() -> (String, Service, TempDir) {
    let (base, service, dir) = serve().await;
    service.set_first_password(PASSWORD).await.unwrap();
    turn_codes_on(dir.path(), &[RECOVERY]).await;
    (base, service, dir)
}

async fn post(url: String, body: Value) -> Response {
    Client::new().post(url).json(&body).send().await.unwrap()
}

async fn log_in(base: &str, password: &str, code: Option<&str>) -> Response {
    let body = match code {
        Some(code) => json!({"password": password, "code": code}),
        None => json!({"password": password}),
    };
    post(format!("{base}/auth/login"), body).await
}

async fn refused_without_a_session(response: Response, code: &str) {
    assert!(!response.headers().contains_key("set-cookie"));
    problem(response, 401, code).await;
}

#[tokio::test]
async fn the_password_alone_no_longer_signs_in() {
    let (base, _service, _dir) = codes_on().await;

    let started = Instant::now();
    for code in [None, Some(""), Some(" - ")] {
        let refused = log_in(&base, PASSWORD, code).await;
        refused_without_a_session(refused, "code_required").await;
    }
    assert!(started.elapsed() < Duration::from_secs(1));

    let signed_in = log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await;
    assert_eq!(signed_in.status(), 204);
}

#[tokio::test]
async fn a_wrong_password_says_nothing_about_the_code() {
    let (base, _service, _dir) = codes_on().await;
    let right = app_code(SECRET, 0);

    for code in [None, Some(right.as_str()), Some("000000")] {
        let refused = log_in(&base, "incorrect horse", code).await;
        refused_without_a_session(refused, "wrong_password").await;
    }

    // Nor was the code used up.
    let signed_in = log_in(&base, PASSWORD, Some(&right)).await;
    assert_eq!(signed_in.status(), 204);
}

#[tokio::test]
async fn a_wrong_code_holds_its_turn_and_a_code_works_once() {
    let (base, _service, _dir) = codes_on().await;
    let started = Instant::now();
    let refused = log_in(&base, PASSWORD, Some(&wrong_code(SECRET))).await;
    refused_without_a_session(refused, "wrong_code").await;
    assert!(started.elapsed() >= Duration::from_secs(1));

    let code = app_code(SECRET, 0);
    assert_eq!(log_in(&base, PASSWORD, Some(&code)).await.status(), 204);
    let again = log_in(&base, PASSWORD, Some(&code)).await;

    refused_without_a_session(again, "wrong_code").await;
}

#[tokio::test]
async fn after_10_wrong_codes_only_a_recovery_code_signs_in() {
    let (base, _service, _dir) = codes_on().await;
    for _ in 0..10 {
        let refused = log_in(&base, PASSWORD, Some(&wrong_code(SECRET))).await;
        refused_without_a_session(refused, "wrong_code").await;
    }

    let started = Instant::now();
    let locked = log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await;
    refused_without_a_session(locked, "codes_locked").await;
    assert!(started.elapsed() >= Duration::from_secs(1));

    let recovered = log_in(&base, PASSWORD, Some("abcd-efgh ijkl-mnop")).await;
    assert_eq!(recovered.status(), 204);
    let again = log_in(&base, PASSWORD, Some(RECOVERY)).await;
    refused_without_a_session(again, "wrong_code").await;
    let unlocked = log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await;
    assert_eq!(unlocked.status(), 204);
}

#[tokio::test]
async fn while_codes_are_off_a_code_is_not_looked_at() {
    let (base, service, _dir) = serve().await;
    service.set_first_password(PASSWORD).await.unwrap();

    let signed_in = log_in(&base, PASSWORD, Some("000000")).await;

    assert_eq!(signed_in.status(), 204);
}

#[tokio::test]
async fn an_api_key_takes_a_code_while_codes_are_on() {
    let (base, service, _dir) = codes_on().await;
    let session = service.start_session().await.unwrap();
    let create = |code: Option<String>| {
        let mut body = json!({"name": "tablet", "scope": "read", "password": PASSWORD});
        if let Some(code) = code {
            body["code"] = code.into();
        }
        let keys = Client::new().post(format!("{base}/api-keys"));
        let keys = keys.header("cookie", format!("pinv_session={session}"));
        keys.json(&body).send()
    };

    let without = create(None).await.unwrap();
    problem(without, 401, "code_required").await;
    let wrong = create(Some(wrong_code(SECRET))).await.unwrap();
    problem(wrong, 401, "wrong_code").await;
    assert_eq!(service.list_api_keys().await.unwrap().len(), 1);
    let created = create(Some(app_code(SECRET, 0))).await.unwrap();

    assert_eq!(created.status(), 201);
}
