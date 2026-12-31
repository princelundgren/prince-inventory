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

/// A server whose password is [`PASSWORD`], with codes off, and the cookie of a session.
async fn signed_in() -> (String, String, Service, TempDir) {
    let (base, service, dir) = serve().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let cookie = session(&service).await;
    (base, cookie, service, dir)
}

/// The `name=value` of a new session's cookie.
async fn session(service: &Service) -> String {
    format!("pinv_session={}", service.start_session().await.unwrap())
}

async fn send(base: &str, path: &str, cookie: &str, body: Value) -> Response {
    let request = Client::new().post(format!("{base}/{path}"));
    let request = request.header("cookie", cookie).json(&body);
    request.send().await.unwrap()
}

async fn codes(base: &str, cookie: &str) -> Value {
    let request = Client::new().get(format!("{base}/auth/codes"));
    let response = request.header("cookie", cookie).send().await.unwrap();
    assert_eq!(response.status(), 200);
    response.json().await.unwrap()
}

async fn answer(response: Response) -> Value {
    assert_eq!(response.status(), 200);
    response.json().await.unwrap()
}

fn secret_of(started: &Value) -> Vec<u8> {
    let secret = started["secret"].as_str().unwrap();
    let secret = totp_rs::Secret::try_from_base32(secret).unwrap();
    secret.as_bytes().to_vec()
}

fn recovery_codes(answer: &Value) -> Vec<String> {
    let codes = answer["recovery_codes"].as_array().unwrap().iter();
    codes
        .map(|code| code.as_str().unwrap().to_owned())
        .collect()
}

async fn start(base: &str, cookie: &str, code: Option<&str>) -> Vec<u8> {
    let body = json!({"password": PASSWORD, "code": code});
    secret_of(&answer(send(base, "auth/codes/start", cookie, body).await).await)
}

/// The cookie a response sets.
fn new_cookie(response: &Response) -> String {
    let cookie = response.headers()["set-cookie"].to_str().unwrap();
    cookie.split(';').next().unwrap().to_owned()
}

async fn status_of_items(base: &str, cookie: &str) -> u16 {
    let items = Client::new().get(format!("{base}/items"));
    let response = items.header("cookie", cookie).send().await.unwrap();
    response.status().as_u16()
}

#[tokio::test]
async fn codes_are_turned_on_with_a_first_code_from_the_new_secret() {
    let (base, cookie, service, _dir) = signed_in().await;
    let other = session(&service).await;
    let off = json!({"on": false, "recovery_codes_left": 0});
    assert_eq!(codes(&base, &cookie).await, off);
    let key = json!({"name": "script", "scope": "read", "password": PASSWORD});
    assert_eq!(send(&base, "api-keys", &cookie, key).await.status(), 201);

    let body = json!({"password": PASSWORD});
    let started = answer(send(&base, "auth/codes/start", &cookie, body).await).await;
    let secret = secret_of(&started);
    assert_eq!(secret.len(), 20);
    let base32 = started["secret"].as_str().unwrap();
    assert_eq!(
        started["url"],
        format!("otpauth://totp/PrinceInventory:admin?secret={base32}&issuer=PrinceInventory")
    );
    let begun = Instant::now();
    let wrong = json!({"code": wrong_code(&secret)});
    let refused = send(&base, "auth/codes", &cookie, wrong).await;
    problem(refused, 401, "wrong_code").await;
    assert!(begun.elapsed() >= Duration::from_secs(1));
    assert_eq!(codes(&base, &cookie).await, off);

    let code = app_code(&secret, 0);
    let on = send(&base, "auth/codes", &cookie, json!({"code": code})).await;

    let kept = new_cookie(&on);
    let on = answer(on).await;
    assert_eq!(on["api_keys"], json!(["script"]));
    let recovery = recovery_codes(&on);
    assert_eq!(recovery.len(), 10);
    for code in &recovery {
        let groups: Vec<&str> = code.split('-').collect();
        assert_eq!(groups.len(), 4, "{code}");
        let is_base32 = |b: u8| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b);
        assert!(
            groups
                .iter()
                .all(|g| g.len() == 4 && g.bytes().all(is_base32)),
            "{code}"
        );
    }
    let distinct: std::collections::HashSet<&String> = recovery.iter().collect();
    assert_eq!(distinct.len(), 10);
    // Every session from before has ended.
    for ended in [&cookie, &other] {
        assert_eq!(status_of_items(&base, ended).await, 401);
    }
    assert_eq!(status_of_items(&base, &kept).await, 200);
    let ten = json!({"on": true, "recovery_codes_left": 10});
    assert_eq!(codes(&base, &kept).await, ten);
    // The first code is used.
    let again = log_in(&base, PASSWORD, Some(&code)).await;
    refused_without_a_session(again, "wrong_code").await;
    let next = log_in(&base, PASSWORD, Some(&app_code(&secret, 1))).await;
    assert_eq!(next.status(), 204);
    let recovered = log_in(&base, PASSWORD, Some(&recovery[3])).await;
    assert_eq!(recovered.status(), 204);
    assert_eq!(codes(&base, &kept).await["recovery_codes_left"], 9);
}

#[tokio::test]
async fn a_new_secret_is_confirmed_by_the_session_that_asked_for_it() {
    let (base, cookie, service, _dir) = signed_in().await;
    let other = session(&service).await;
    let secret = start(&base, &cookie, None).await;
    let body = || json!({"code": app_code(&secret, 0)});

    let refused = send(&base, "auth/codes", &other, body()).await;

    problem(refused, 409, "codes_not_started").await;
    assert_eq!(codes(&base, &cookie).await["on"], false);
    let on = send(&base, "auth/codes", &cookie, body()).await;
    assert_eq!(on.status(), 200);
}

#[tokio::test]
async fn the_codes_in_use_stay_until_the_new_secret_is_confirmed() {
    let (base, _service, _dir) = codes_on().await;
    let signed_in = log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await;
    let cookie = new_cookie(&signed_in);

    let secret = start(&base, &cookie, Some(&app_code(SECRET, 1))).await;

    assert_eq!(codes(&base, &cookie).await["recovery_codes_left"], 1);
    let old = log_in(&base, PASSWORD, Some(RECOVERY)).await;
    assert_eq!(old.status(), 204);
    let code = json!({"code": app_code(&secret, 0)});
    assert_eq!(send(&base, "auth/codes", &cookie, code).await.status(), 200);
    let old = log_in(&base, PASSWORD, Some(&app_code(SECRET, 1))).await;
    refused_without_a_session(old, "wrong_code").await;
    let new = log_in(&base, PASSWORD, Some(&app_code(&secret, 1))).await;
    assert_eq!(new.status(), 204);
}

#[tokio::test]
async fn starting_a_new_secret_uses_up_its_code() {
    let (base, _service, _dir) = codes_on().await;
    let cookie = new_cookie(&log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await);

    start(&base, &cookie, Some(RECOVERY)).await;

    assert_eq!(codes(&base, &cookie).await["recovery_codes_left"], 0);
    let again = log_in(&base, PASSWORD, Some(RECOVERY)).await;
    refused_without_a_session(again, "wrong_code").await;
}

#[tokio::test]
async fn every_change_takes_the_password_and_a_code_again() {
    let (base, _service, _dir) = codes_on().await;
    let cookie = new_cookie(&log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await);
    let code = app_code(SECRET, 1);

    for path in ["auth/codes/start", "auth/codes/recovery", "auth/codes/off"] {
        for (body, status, error) in [
            (json!({"code": code}), 422, "validation"),
            (
                json!({"password": "incorrect horse", "code": code}),
                401,
                "wrong_password",
            ),
            (json!({"password": PASSWORD}), 401, "code_required"),
            (
                json!({"password": PASSWORD, "code": wrong_code(SECRET)}),
                401,
                "wrong_code",
            ),
            (
                json!({"password": "a".repeat(9000), "code": code}),
                413,
                "payload_too_large",
            ),
        ] {
            let started = Instant::now();
            let refused = send(&base, path, &cookie, body).await;
            problem(refused, status, error).await;
            // A wrong guess holds its turn, as when signing in.
            if matches!(error, "wrong_password" | "wrong_code") {
                assert!(
                    started.elapsed() >= Duration::from_secs(1),
                    "{path} {error}"
                );
            }
        }
    }

    let unchanged = json!({"on": true, "recovery_codes_left": 1});
    assert_eq!(codes(&base, &cookie).await, unchanged);
    let long = json!({"code": "1".repeat(9000)});
    let refused = send(&base, "auth/codes", &cookie, long).await;
    problem(refused, 413, "payload_too_large").await;
}

#[tokio::test]
async fn new_recovery_codes_replace_the_old_ones() {
    let (base, _service, _dir) = codes_on().await;
    let cookie = new_cookie(&log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await);

    let body = json!({"password": PASSWORD, "code": app_code(SECRET, 1)});
    let replaced = answer(send(&base, "auth/codes/recovery", &cookie, body).await).await;

    let new = recovery_codes(&replaced);
    assert_eq!(new.len(), 10);
    let old = log_in(&base, PASSWORD, Some(RECOVERY)).await;
    refused_without_a_session(old, "wrong_code").await;
    let new = log_in(&base, PASSWORD, Some(&new[0])).await;
    assert_eq!(new.status(), 204);
}

#[tokio::test]
async fn turning_codes_off_keeps_the_sessions() {
    let (base, _service, _dir) = codes_on().await;
    let cookie = new_cookie(&log_in(&base, PASSWORD, Some(&app_code(SECRET, 0))).await);

    let body = json!({"password": PASSWORD, "code": app_code(SECRET, 1)});
    let off = send(&base, "auth/codes/off", &cookie, body).await;

    assert_eq!(off.status(), 204);
    let gone = json!({"on": false, "recovery_codes_left": 0});
    assert_eq!(codes(&base, &cookie).await, gone);
    assert_eq!(log_in(&base, PASSWORD, None).await.status(), 204);
}

#[tokio::test]
async fn there_are_no_recovery_codes_to_replace_while_codes_are_off() {
    let (base, cookie, _service, _dir) = signed_in().await;

    let body = json!({"password": PASSWORD});
    let refused = send(&base, "auth/codes/recovery", &cookie, body).await;

    problem(refused, 409, "conflict").await;
    assert_eq!(codes(&base, &cookie).await["recovery_codes_left"], 0);
}

#[tokio::test]
async fn the_new_session_of_an_https_page_is_secure() {
    let (base, cookie, _service, _dir) = signed_in().await;
    let secret = start(&base, &cookie, None).await;
    let host = base.strip_prefix("http://").unwrap();
    let host = host.strip_suffix("/api/v1").unwrap();

    let request = Client::new().post(format!("{base}/auth/codes"));
    let request = request
        .header("cookie", &cookie)
        .header("origin", format!("https://{host}"))
        .json(&json!({"code": app_code(&secret, 0)}));
    let on = request.send().await.unwrap();

    let set = on.headers()["set-cookie"].to_str().unwrap();
    for attribute in ["Secure", "HttpOnly", "SameSite=Lax", "Path=/api"] {
        assert!(set.contains(attribute), "{set}");
    }
}
