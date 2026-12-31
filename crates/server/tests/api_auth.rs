//! First-run setup, signing in and signing out over HTTP.

mod common;

use std::time::Duration;

use common::{add_person, problem, serve, serve_with};
use prince_inventory_core::PersonId;
use prince_inventory_server::service::Service;
use prince_inventory_server::{ServerOptions, db};
use reqwest::{Client, RequestBuilder, Response};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio::time::Instant;

const PASSWORD: &str = "correct horse battery";
const WRONG: &str = "incorrect horse";
const TOKEN: &str = "the setup token";

/// A server with no password, whose setup token is [`TOKEN`].
async fn first_run() -> (String, Service, TempDir) {
    serve_with(ServerOptions {
        setup_token: Some(TOKEN.to_owned()),
        ..ServerOptions::default()
    })
    .await
}

/// A server whose password is [`PASSWORD`].
async fn set_up() -> (String, Service, TempDir) {
    let (base, service, dir) = serve().await;
    service.set_first_password(PASSWORD).await.unwrap();
    (base, service, dir)
}

fn setup(base: &str, token: &str, password: &str) -> RequestBuilder {
    let body = json!({"token": token, "name": "Ann", "password": password});
    Client::new().post(format!("{base}/auth/setup")).json(&body)
}

fn log_in(base: &str, password: &str) -> RequestBuilder {
    let body = json!({"password": password});
    Client::new().post(format!("{base}/auth/login")).json(&body)
}

fn set_cookie(response: &Response) -> &str {
    response.headers()["set-cookie"].to_str().unwrap()
}

/// The `name=value` a browser sends back.
fn cookie(response: &Response) -> String {
    set_cookie(response).split(';').next().unwrap().to_owned()
}

fn attributes(response: &Response) -> Vec<&str> {
    let mut attributes: Vec<&str> = set_cookie(response).split("; ").skip(1).collect();
    attributes.sort_unstable();
    attributes
}

async fn items_with(base: &str, cookie: &str) -> Response {
    let items = Client::new().get(format!("{base}/items"));
    items.header("cookie", cookie).send().await.unwrap()
}

async fn state(base: &str, request: impl FnOnce(RequestBuilder) -> RequestBuilder) -> Value {
    let session = Client::new().get(format!("{base}/auth/session"));
    let response = request(session).send().await.unwrap();
    assert_eq!(response.status(), 200);
    response.json::<Value>().await.unwrap()["state"].take()
}

/// The `person` of the session answer to a browser that sends `cookie`.
async fn person(base: &str, cookie: &str) -> Value {
    let session = Client::new().get(format!("{base}/auth/session"));
    let response = session.header("cookie", cookie).send().await.unwrap();
    response.json::<Value>().await.unwrap()["person"].take()
}

#[tokio::test]
async fn setup_sets_the_password_and_signs_in_once() {
    let (base, service, _dir) = first_run().await;
    assert_eq!(state(&base, |r| r).await, "setup_required");

    let wrong = setup(&base, WRONG, PASSWORD).send().await.unwrap();
    problem(wrong, 401, "wrong_setup_token").await;
    let short = setup(&base, TOKEN, "short").send().await.unwrap();
    problem(short, 422, "validation").await;
    let done = setup(&base, TOKEN, PASSWORD).send().await.unwrap();

    assert_eq!(done.status(), 204);
    let signed_in = state(&base, |r| r.header("cookie", cookie(&done))).await;
    assert_eq!(signed_in, "signed_in");
    assert!(service.check_password(PASSWORD).await.unwrap());
    for token in [TOKEN, WRONG] {
        let again = setup(&base, token, PASSWORD).send().await.unwrap();
        problem(again, 409, "already_set_up").await;
    }
}

#[tokio::test]
async fn the_session_says_who_is_signed_in() {
    let (base, _service, _dir) = first_run().await;
    let body = json!({"token": TOKEN, "name": " Ann ", "password": PASSWORD});
    let request = Client::new().post(format!("{base}/auth/setup")).json(&body);

    let done = request.send().await.unwrap();

    assert_eq!(done.status(), 204);
    let signed_in = person(&base, &cookie(&done)).await;
    assert_eq!(signed_in, json!({"id": 1, "name": "Ann"}));
    assert_eq!(person(&base, "").await, Value::Null);
}

#[tokio::test]
async fn setup_refuses_a_blank_name_and_sets_nothing() {
    let (base, _service, _dir) = first_run().await;
    let body = json!({"token": TOKEN, "name": "  ", "password": PASSWORD});
    let request = Client::new().post(format!("{base}/auth/setup")).json(&body);

    let refused = request.send().await.unwrap();

    problem(refused, 422, "validation").await;
    assert_eq!(state(&base, |r| r).await, "setup_required");
}

#[tokio::test]
async fn of_two_setups_at_once_one_is_refused() {
    let (base, _service, _dir) = first_run().await;

    let (one, other) = tokio::join!(
        setup(&base, TOKEN, "the first password").send(),
        setup(&base, TOKEN, "the second password").send()
    );
    let (one, other) = (one.unwrap(), other.unwrap());

    let (won, lost) = if one.status() == 204 {
        (one, other)
    } else {
        (other, one)
    };
    assert_eq!(won.status(), 204);
    problem(lost, 409, "already_set_up").await;
}

#[tokio::test]
async fn signing_in_before_setup_says_that_setup_is_needed() {
    let (base, _service, _dir) = first_run().await;
    // Holds the turn for a second.
    let guess = tokio::spawn(setup(&base, WRONG, PASSWORD).send());
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = Instant::now();

    let refused = log_in(&base, PASSWORD).send().await.unwrap();

    problem(refused, 409, "setup_required").await;
    assert!(started.elapsed() < Duration::from_millis(500));
    guess.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_wrong_password_is_its_own_401() {
    let (base, _service, _dir) = set_up().await;

    for password in [WRONG, "short"] {
        let refused = log_in(&base, password).send().await.unwrap();

        assert_eq!(refused.headers()["www-authenticate"], "Bearer");
        assert!(!refused.headers().contains_key("set-cookie"));
        problem(refused, 401, "wrong_password").await;
    }
}

#[tokio::test]
async fn the_state_is_signed_in_for_a_session_only() {
    let (base, _service, _dir) = set_up().await;
    let session = cookie(&log_in(&base, PASSWORD).send().await.unwrap());

    assert_eq!(state(&base, |r| r).await, "signed_out");
    let with_cookie = state(&base, |r| r.header("cookie", &session)).await;
    assert_eq!(with_cookie, "signed_in");
    let with_key = state(&base, |r| r.bearer_auth(common::TEST_KEY)).await;
    assert_eq!(with_key, "signed_out");
    let ended = state(&base, |r| r.header("cookie", "pinv_session=unknown")).await;
    assert_eq!(ended, "signed_out");
}

#[tokio::test]
async fn the_cookie_is_kept_from_scripts_and_other_sites_for_30_days() {
    let (base, _service, _dir) = set_up().await;
    let host = base.strip_prefix("http://").unwrap();
    let host = host.strip_suffix("/api/v1").unwrap();
    let plain = ["HttpOnly", "Max-Age=2592000", "Path=/api", "SameSite=Lax"];
    let secure = [plain.as_slice(), &["Secure"]].concat();

    let without_origin = log_in(&base, PASSWORD).send().await.unwrap();
    assert_eq!(without_origin.status(), 204);
    assert!(cookie(&without_origin).starts_with("pinv_session="));
    assert_eq!(attributes(&without_origin), plain);
    for (scheme, expected) in [("http", plain.as_slice()), ("https", &secure)] {
        let request = log_in(&base, PASSWORD).header("origin", format!("{scheme}://{host}"));
        let response = request.send().await.unwrap();
        assert_eq!(attributes(&response), expected, "{scheme}");
    }
}

#[tokio::test]
async fn signing_out_ends_the_session_and_clears_the_cookie() {
    let (base, _service, _dir) = set_up().await;
    let session = cookie(&log_in(&base, PASSWORD).send().await.unwrap());

    let out = Client::new().post(format!("{base}/auth/logout"));
    let out = out.header("cookie", &session).send().await.unwrap();

    assert_eq!(out.status(), 204);
    assert_eq!(cookie(&out), "pinv_session=");
    let cleared = attributes(&out);
    assert!(cleared.contains(&"Path=/api"), "{cleared:?}");
    assert!(cleared.contains(&"Max-Age=0"), "{cleared:?}");
    let refused = items_with(&base, &session).await;
    problem(refused, 401, "unauthenticated").await;
}

#[tokio::test]
async fn another_site_can_neither_use_the_session_nor_sign_in() {
    let (base, service, _dir) = set_up().await;
    let session = cookie(&log_in(&base, PASSWORD).send().await.unwrap());
    let http = Client::new();
    let write = || {
        http.post(format!("{base}/tags"))
            .header("cookie", &session)
            .json(&json!({"name": "wood"}))
    };

    for (name, value) in [
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-site", "same-site"),
        ("origin", "https://evil.example"),
    ] {
        let forged = write().header(name, value).send().await.unwrap();
        problem(forged, 403, "cross_site_request").await;
        let forged = log_in(&base, PASSWORD).header(name, value).send().await;
        problem(forged.unwrap(), 403, "cross_site_request").await;
    }

    let page = Default::default();
    assert_eq!(service.list_tags(page).await.unwrap().total, 0);
    let own = write().header("sec-fetch-site", "same-origin").send();
    assert_eq!(own.await.unwrap().status(), 201);
}

#[tokio::test]
async fn a_refused_body_does_not_quote_the_password() {
    let (base, _service, _dir) = first_run().await;
    let http = Client::new();

    for path in ["auth/login", "auth/setup"] {
        for body in [json!(PASSWORD), json!({"password": [PASSWORD]})] {
            let refused = http.post(format!("{base}/{path}")).json(&body);
            let refused = refused.send().await.unwrap();

            assert_eq!(refused.status(), 422);
            let said = refused.text().await.unwrap();
            assert!(!said.contains(PASSWORD), "{said}");
        }
    }
}

#[tokio::test]
async fn anyone_may_send_only_a_small_body() {
    let (base, _service, _dir) = set_up().await;
    // The longest password, with every byte escaped as JSON allows.
    let longest = format!(r#"{{"password": "{}"}}"#, r"\u0061".repeat(1024));
    let longest = Client::new()
        .post(format!("{base}/auth/login"))
        .header("content-type", "application/json")
        .body(longest);
    let refused = longest.send().await.unwrap();
    problem(refused, 401, "wrong_password").await;

    for request in [
        log_in(&base, &"a".repeat(9000)),
        setup(&base, TOKEN, &"a".repeat(9000)),
    ] {
        let refused = request.send().await.unwrap();
        let refused = problem(refused, 413, "payload_too_large").await;
        assert_eq!(refused.detail, "the body is too large");
    }
}

#[tokio::test]
async fn hanging_up_does_not_skip_the_wait() {
    let (base, _service, _dir) = set_up().await;
    let address = base.strip_prefix("http://").unwrap();
    let address = address.strip_suffix("/api/v1").unwrap();
    let body = json!({"password": WRONG}).to_string();
    let guess = format!(
        "POST /api/v1/auth/login HTTP/1.1\r\nHost: localhost\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    for _ in 0..3 {
        let mut connection = TcpStream::connect(address).await.unwrap();
        connection.write_all(guess.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let started = Instant::now();

    let right = log_in(&base, PASSWORD).send().await.unwrap();

    assert_eq!(right.status(), 204);
    assert!(started.elapsed() >= Duration::from_millis(2000));
}

#[tokio::test]
async fn a_full_queue_answers_busy_and_keys_still_work() {
    let (base, _service, _dir) = set_up().await;
    let queued = Instant::now();
    let mut guesses = JoinSet::new();
    for _ in 0..8 {
        let guess = log_in(&base, WRONG).send();
        guesses.spawn(async move { (guess.await, queued.elapsed()) });
    }
    tokio::time::sleep(Duration::from_millis(100)).await;

    let started = Instant::now();
    let items = common::http().get(format!("{base}/items")).send();
    assert_eq!(items.await.unwrap().status(), 200);
    assert!(started.elapsed() < Duration::from_secs(1));

    let mut refused_at_once = 0;
    while let Some(joined) = guesses.join_next().await {
        let (response, after) = joined.unwrap();
        let response = response.unwrap();
        // A guess that was taken in holds its place for a second at least.
        if response.status() == 503 && after < Duration::from_millis(900) {
            assert_eq!(response.headers()["retry-after"], "5");
            problem(response, 503, "busy").await;
            refused_at_once += 1;
        }
    }
    assert_eq!(refused_at_once, 3);
    let right = log_in(&base, PASSWORD).send().await.unwrap();
    assert_eq!(right.status(), 204);
}

const ANN: PersonId = PersonId(1);

/// A server where Ann, the first person, and Bo have [`PASSWORD`], and Ann has a session.
struct TwoPeople {
    base: String,
    _dir: TempDir,
    pool: SqlitePool,
    bo: PersonId,
    anns_cookie: String,
}

async fn two_people() -> TwoPeople {
    let (base, service, dir) = serve().await;
    service.set_first_person("Ann", PASSWORD).await.unwrap();
    let bo = add_person(dir.path(), "Bo").await;
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    let anns_cookie = session_cookie_of(&service, ANN).await;
    TwoPeople {
        base,
        _dir: dir,
        pool,
        bo,
        anns_cookie,
    }
}

async fn session_cookie_of(service: &Service, person: PersonId) -> String {
    let token = service.start_session_of(person).await.unwrap();
    format!("pinv_session={token}")
}

impl TwoPeople {
    async fn rename(&self, name: &str) -> Response {
        let request = Client::new().patch(format!("{}/auth/me", self.base));
        let request = request.header("cookie", &self.anns_cookie);
        request.json(&json!({ "name": name })).send().await.unwrap()
    }
}

#[tokio::test]
async fn an_api_key_does_not_rename() {
    let home = two_people().await;
    let base = &home.base;

    let name = common::http().patch(format!("{base}/auth/me"));
    let name = name.json(&json!({"name": "Cy"})).send().await.unwrap();

    problem(name, 403, "insufficient_scope").await;
    assert_eq!(person(base, &home.anns_cookie).await["name"], "Ann");
}

#[tokio::test]
async fn a_person_renames_themselves() {
    let home = two_people().await;

    let renamed = home.rename(" Annie ").await;

    assert_eq!(renamed.status(), 200);
    let renamed: Value = renamed.json().await.unwrap();
    assert_eq!(renamed, json!({"id": 1, "name": "Annie"}));
    assert_eq!(person(&home.base, &home.anns_cookie).await, renamed);
    let case_only = home.rename("ANNIE").await;
    assert_eq!(case_only.status(), 200);
}

#[tokio::test]
async fn a_name_of_another_person_is_taken_also_once_they_are_removed() {
    let home = two_people().await;

    problem(home.rename("bo").await, 409, "conflict").await;
    sqlx::query("UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z' WHERE id = ?")
        .bind(home.bo.0)
        .execute(&home.pool)
        .await
        .unwrap();
    problem(home.rename("BO").await, 409, "conflict").await;
    problem(home.rename("  ").await, 422, "validation").await;

    assert_eq!(person(&home.base, &home.anns_cookie).await["name"], "Ann");
}
