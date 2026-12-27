//! Passkeys over HTTP: adding, listing and removing them.

#[path = "common/codes.rs"]
mod codes;
mod common;
#[path = "common/passkeys.rs"]
mod passkeys;

use codes::{SECRET, app_code, turn_codes_on, wrong_code};
use common::{HeldRequest, PASSWORD, TEST_KEY, problem};
use passkeys::{
    Device, PUBLIC_URL, Site, add_passkey, finish_adding, options, passkeys as listed, post, send,
    serve, session, start_adding,
};
use prince_inventory_server::db;
use prince_inventory_server::service::{self, Service};
use reqwest::{Client, Method, Response, header};
use serde_json::{Value, json};
use tempfile::TempDir;

/// A server, the cookie of a session of it, and the public site.
async fn signed_in() -> (String, String, Site, Service, TempDir) {
    let (base, service, dir) = serve().await;
    let cookie = session(&service).await;
    (base, cookie, Site::public(), service, dir)
}

async fn remove(base: &str, site: &Site, cookie: &str, id: &Value) -> Response {
    let request = Client::new().delete(format!("{base}/auth/passkeys/{id}"));
    let request = request
        .header(header::HOST, &site.host)
        .header(header::ORIGIN, &site.origin)
        .header(header::COOKIE, cookie);
    request.send().await.unwrap()
}

async fn status_of_items(base: &str, cookie: &str) -> u16 {
    let items = Client::new().get(format!("{base}/items"));
    let response = items.header(header::COOKIE, cookie).send().await.unwrap();
    response.status().as_u16()
}

async fn stored_passkeys(dir: &TempDir) -> i64 {
    let pool = pool(dir).await;
    sqlx::query_scalar("SELECT COUNT(*) FROM passkeys")
        .fetch_one(&pool)
        .await
        .unwrap()
}

async fn pool(dir: &TempDir) -> sqlx::SqlitePool {
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    db::connect_sqlite(&url).await.unwrap()
}

/// Stores passkeys of another host that no device has, until there are `count`.
async fn fill_up_to(dir: &TempDir, count: i64) {
    let pool = pool(dir).await;
    let stored = stored_passkeys(dir).await;
    for n in stored..count {
        sqlx::query(
            "INSERT INTO passkeys (name, host, credential_id, credential) \
             VALUES (?, 'other.example.com', ?, '{}')",
        )
        .bind(format!("filler {n}"))
        .bind(n.to_le_bytes().as_slice())
        .execute(&pool)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a_passkey_is_added_listed_and_removed() {
    let (base, cookie, site, _service, _dir) = signed_in().await;
    assert!(listed(&base, &cookie).await.is_empty());
    let mut device = Device::new();

    let started = start_adding(&base, &site, &cookie, " Phone ", None).await;
    let asked = options(started).await;
    assert_eq!(asked["rp"]["id"], "inventory.example.com");
    assert_eq!(asked["rp"]["name"], "PrinceInventory");
    assert_eq!(asked["user"]["name"], "admin");
    let selection = &asked["authenticatorSelection"];
    assert_eq!(selection["userVerification"], "required");
    let made = device.make(&site, &asked);
    let added = finish_adding(&base, &site, &cookie, &made).await;

    assert_eq!(added.status(), 201);
    let location = added.headers()["location"].to_str().unwrap().to_owned();
    let added: Value = added.json().await.unwrap();
    assert_eq!(location, format!("/api/v1/auth/passkeys/{}", added["id"]));
    assert_eq!(added["name"], "Phone");
    assert_eq!(added["host"], "inventory.example.com");
    assert_eq!(added["last_used_at"], Value::Null);
    assert_eq!(listed(&base, &cookie).await, std::slice::from_ref(&added));

    let removed = remove(&base, &site, &cookie, &added["id"]).await;

    assert_eq!(removed.status(), 204);
}

#[tokio::test]
async fn every_passkey_is_for_the_same_user_and_not_the_same_one_twice() {
    let (base, cookie, site, _service, _dir) = signed_in().await;
    let mut device = Device::new();
    let first = options(start_adding(&base, &site, &cookie, "one", None).await).await;
    assert!(
        first["excludeCredentials"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    let made = device.make(&site, &first);
    let added = finish_adding(&base, &site, &cookie, &made).await;
    assert_eq!(added.status(), 201);

    let second = options(start_adding(&base, &site, &cookie, "two", None).await).await;

    assert_eq!(second["user"]["id"], first["user"]["id"]);
    assert_eq!(second["excludeCredentials"][0]["id"], made["id"]);
    assert_ne!(second["challenge"], first["challenge"]);
    // Those of another host are of no use to the device there.
    let local = Site::local(&base);
    let elsewhere = options(start_adding(&base, &local, &cookie, "two", None).await).await;
    assert!(
        elsewhere["excludeCredentials"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
}

#[tokio::test]
async fn passkeys_work_only_at_an_https_public_url_and_at_localhost() {
    let (base, cookie, _site, _service, _dir) = signed_in().await;
    let port = base.trim_end_matches("/api/v1").rsplit_once(':').unwrap().1;

    for origin in [
        "http://inventory.example.com".to_owned(),
        format!("{PUBLIC_URL}:8443"),
        format!("http://127.0.0.1:{port}"),
    ] {
        let site = Site::new(&origin);
        let refused = start_adding(&base, &site, &cookie, "phone", None).await;
        problem(refused, 409, "passkeys_unavailable").await;
    }
    // Without an `Origin` there is no saying where the caller is.
    let request = Client::new().post(format!("{base}/auth/passkeys/start"));
    let request = request.header(header::COOKIE, &cookie);
    let body = json!({ "name": "phone", "password": PASSWORD });
    problem(send(request, &body).await, 409, "passkeys_unavailable").await;
    for origin in [
        format!("{PUBLIC_URL}:443"),
        format!("http://localhost:{port}"),
        "https://localhost".to_owned(),
        "http://localhost:1".to_owned(),
    ] {
        let site = Site::new(&origin);
        let started = start_adding(&base, &site, &cookie, "phone", None).await;
        assert_eq!(started.status(), 200, "{origin}");
    }
}

#[tokio::test]
async fn a_passkey_made_for_another_address_or_without_the_user_is_refused() {
    let (base, cookie, site, _service, dir) = signed_in().await;
    let spoofed = Site::new("https://inventory.example.com:444");

    let asked = options(start_adding(&base, &site, &cookie, "phone", None).await).await;
    let made = Device::new().make(&spoofed, &asked);
    let refused = finish_adding(&base, &site, &cookie, &made).await;
    problem(refused, 401, "passkey_refused").await;

    let mut asked = options(start_adding(&base, &site, &cookie, "phone", None).await).await;
    asked["authenticatorSelection"]["userVerification"] = "discouraged".into();
    let made = Device::new().make(&site, &asked);
    let refused = finish_adding(&base, &site, &cookie, &made).await;
    problem(refused, 401, "passkey_refused").await;

    let asked = options(start_adding(&base, &site, &cookie, "phone", None).await).await;
    let mut made = Device::new().make(&site, &asked);
    made["response"] = json!({});
    let refused = finish_adding(&base, &site, &cookie, &made).await;
    problem(refused, 401, "passkey_refused").await;

    assert_eq!(stored_passkeys(&dir).await, 0);
}

#[tokio::test]
async fn the_answer_of_a_current_browser_is_taken() {
    let (base, cookie, site, _service, _dir) = signed_in().await;
    let asked = options(start_adding(&base, &site, &cookie, "phone", None).await).await;
    let mut made = Device::new().make(&site, &asked);
    // As `PublicKeyCredential.toJSON()` has it, unlike the test device.
    made.as_object_mut().unwrap().remove("extensions");
    made["authenticatorAttachment"] = "platform".into();
    made["clientExtensionResults"] = json!({ "credProps": { "rk": true } });
    made["response"]["transports"] = json!(["internal", "hybrid"]);
    made["response"]["publicKeyAlgorithm"] = (-7).into();
    made["response"]["publicKey"] = "AAAA".into();
    made["response"]["authenticatorData"] = "AAAA".into();

    let added = finish_adding(&base, &site, &cookie, &made).await;

    assert_eq!(added.status(), 201);
}

#[tokio::test]
async fn a_challenge_for_adding_is_the_sessions_newest_and_works_once() {
    let (base, cookie, site, service, dir) = signed_in().await;
    let other = session(&service).await;
    let mut device = Device::new();

    let none = finish_adding(&base, &site, &cookie, &json!({})).await;
    problem(none, 409, "passkey_not_started").await;

    let older = options(start_adding(&base, &site, &cookie, "older", None).await).await;
    let newer = options(start_adding(&base, &site, &cookie, "newer", None).await).await;
    let for_older = device.make(&site, &older);
    let for_newer = device.make(&site, &newer);
    let theirs = finish_adding(&base, &site, &other, &for_newer).await;
    problem(theirs, 409, "passkey_not_started").await;
    let replaced = finish_adding(&base, &site, &cookie, &for_older).await;
    problem(replaced, 401, "passkey_refused").await;
    let used_up = finish_adding(&base, &site, &cookie, &for_newer).await;
    problem(used_up, 409, "passkey_not_started").await;

    assert_eq!(stored_passkeys(&dir).await, 0);
}

#[tokio::test]
async fn adding_takes_the_password_and_while_codes_are_on_a_code() {
    let (base, cookie, site, _service, dir) = signed_in().await;
    let start = async |password: &str, code: Option<&str>| {
        let body = json!({ "name": "phone", "password": password, "code": code });
        send(post(&base, "auth/passkeys/start", &site, &cookie), &body).await
    };

    let wrong = start("incorrect horse", None).await;
    problem(wrong, 401, "wrong_password").await;
    turn_codes_on(dir.path(), &["ABCDEFGHIJKLMNOP"]).await;
    let without = start(PASSWORD, None).await;
    problem(without, 401, "code_required").await;
    let wrong = start(PASSWORD, Some(&wrong_code(SECRET))).await;
    problem(wrong, 401, "wrong_code").await;
    let code = app_code(SECRET, 0);
    assert_eq!(start(PASSWORD, Some(&code)).await.status(), 200);
    let again = start(PASSWORD, Some(&code)).await;

    problem(again, 401, "wrong_code").await;
}

#[tokio::test]
async fn a_name_that_cannot_be_used_is_refused_before_a_code_is_used_up() {
    let (base, cookie, site, _service, dir) = signed_in().await;
    add_passkey(&base, &site, &cookie, &mut Device::new(), "phone").await;
    turn_codes_on(dir.path(), &["ABCDEFGHIJKLMNOP"]).await;
    let code = Some("ABCDEFGHIJKLMNOP");

    let blank = start_adding(&base, &site, &cookie, "  ", code).await;
    problem(blank, 422, "validation").await;
    let taken = start_adding(&base, &site, &cookie, " phone ", code).await;
    problem(taken, 409, "conflict").await;

    let started = start_adding(&base, &site, &cookie, "tablet", code).await;
    assert_eq!(started.status(), 200);
}

#[tokio::test]
async fn a_name_and_room_are_checked_again_when_the_passkey_is_stored() {
    let (base, cookie, site, service, dir) = signed_in().await;
    let other = session(&service).await;
    let mut device = Device::new();
    let mine = options(start_adding(&base, &site, &cookie, "phone", None).await).await;
    let theirs = options(start_adding(&base, &site, &other, "phone", None).await).await;
    let theirs = device.make(&site, &theirs);
    let first = finish_adding(&base, &site, &other, &theirs).await;
    assert_eq!(first.status(), 201);

    let mine = device.make(&site, &mine);
    let taken = finish_adding(&base, &site, &cookie, &mine).await;
    problem(taken, 409, "conflict").await;

    let asked = options(start_adding(&base, &site, &cookie, "one more", None).await).await;
    fill_up_to(&dir, 20).await;
    let made = device.make(&site, &asked);
    let full = finish_adding(&base, &site, &cookie, &made).await;
    problem(full, 409, "conflict").await;
    assert_eq!(stored_passkeys(&dir).await, 20);
}

#[tokio::test]
async fn at_most_20_passkeys_are_kept() {
    let (base, cookie, site, _service, dir) = signed_in().await;
    fill_up_to(&dir, 19).await;
    let last = start_adding(&base, &site, &cookie, "the 20th", None).await;
    assert_eq!(last.status(), 200);
    fill_up_to(&dir, 20).await;

    let refused = start_adding(&base, &site, &cookie, "the 21st", None).await;

    let refused = problem(refused, 409, "conflict").await;
    assert!(refused.detail.contains("20"), "{}", refused.detail);
}

#[tokio::test]
async fn a_session_that_ended_while_the_passkey_was_sent_adds_none() {
    let (base, cookie, site, service, dir) = signed_in().await;
    let asked = options(start_adding(&base, &site, &cookie, "intruder", None).await).await;
    let body = json!({ "credential": Device::new().make(&site, &asked) }).to_string();
    let headers = format!("Cookie: {cookie}\r\nContent-Type: application/json\r\n");
    let held = HeldRequest::open(&base, "POST", "auth/passkeys", &headers, &body).await;

    let pool = pool(&dir).await;
    service::reset_password(&pool, "the new password")
        .await
        .unwrap();

    assert_eq!(held.send_body().await, "HTTP/1.1 401 Unauthorized");
    assert!(service.has_password().await.unwrap());
    assert_eq!(stored_passkeys(&dir).await, 0);
}

#[tokio::test]
async fn removing_a_passkey_ends_every_session_and_gives_this_browser_a_new_one() {
    let (base, cookie, site, service, _dir) = signed_in().await;
    let other = session(&service).await;
    let phone = add_passkey(&base, &site, &cookie, &mut Device::new(), "phone").await;

    let unknown = remove(&base, &site, &cookie, &json!(999)).await;
    problem(unknown, 404, "not_found").await;
    assert_eq!(status_of_items(&base, &other).await, 200);
    let removed = remove(&base, &site, &cookie, &phone["id"]).await;

    assert_eq!(removed.status(), 204);
    let kept = removed.headers()["set-cookie"].to_str().unwrap().to_owned();
    for attribute in ["HttpOnly", "SameSite=Lax", "Secure", "Path=/api"] {
        assert!(kept.contains(attribute), "{kept}");
    }
    let kept = kept.split(';').next().unwrap();
    assert_eq!(status_of_items(&base, &cookie).await, 401);
    assert_eq!(status_of_items(&base, &other).await, 401);
    assert_eq!(status_of_items(&base, kept).await, 200);
    assert!(listed(&base, kept).await.is_empty());
}

#[tokio::test]
async fn turning_codes_on_names_the_passkeys_that_still_work() {
    let (base, cookie, site, _service, _dir) = signed_in().await;
    add_passkey(&base, &site, &cookie, &mut Device::new(), "tablet").await;
    add_passkey(&base, &site, &cookie, &mut Device::new(), "phone").await;
    let body = json!({ "password": PASSWORD });
    let started = send(post(&base, "auth/codes/start", &site, &cookie), &body).await;
    let started: Value = started.json().await.unwrap();
    let secret = started["secret"].as_str().unwrap();
    let secret = totp_rs::Secret::try_from_base32(secret).unwrap();

    let code = json!({ "code": app_code(secret.as_bytes(), 0) });
    let on = send(post(&base, "auth/codes", &site, &cookie), &code).await;

    let on: Value = on.json().await.unwrap();
    assert_eq!(on["passkeys"], json!(["phone", "tablet"]));
}

#[tokio::test]
async fn no_api_key_reaches_the_passkeys() {
    let (base, cookie, site, _service, dir) = signed_in().await;
    let phone = add_passkey(&base, &site, &cookie, &mut Device::new(), "phone").await;
    let id = &phone["id"];
    let routes = [
        (Method::GET, "auth/passkeys".to_owned()),
        (Method::POST, "auth/passkeys".to_owned()),
        (Method::POST, "auth/passkeys/start".to_owned()),
        (Method::DELETE, format!("auth/passkeys/{id}")),
    ];

    for (method, path) in routes {
        let request = Client::new().request(method, format!("{base}/{path}"));
        let response = request.bearer_auth(TEST_KEY).json(&json!({})).send().await;
        problem(response.unwrap(), 403, "insufficient_scope").await;
    }

    assert_eq!(stored_passkeys(&dir).await, 1);
}

#[tokio::test]
async fn adding_takes_bodies_of_at_most_8_kib() {
    let (base, cookie, site, _service, _dir) = signed_in().await;
    let big = "x".repeat(9000);

    for (path, body) in [
        (
            "auth/passkeys/start",
            json!({ "name": "n", "password": big }),
        ),
        ("auth/passkeys", json!({ "credential": { "id": big } })),
    ] {
        let refused = send(post(&base, path, &site, &cookie), &body).await;
        problem(refused, 413, "payload_too_large").await;
    }
}
