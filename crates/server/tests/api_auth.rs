//! First-run setup, signing in and signing out over HTTP.

#[path = "common/codes.rs"]
mod codes;
mod common;

use std::time::Duration;

use codes::{SECRET, app_code, turn_codes_on};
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

/// The `public_url` of the session answer of a server with `urls`, signed in and signed out.
async fn public_url(urls: &[&str]) -> (Value, Value) {
    let (base, service, _dir) = serve_with(ServerOptions {
        public_urls: urls.iter().map(|url| url.parse().unwrap()).collect(),
        ..ServerOptions::default()
    })
    .await;
    let session = async |cookie: &str| {
        let session = Client::new().get(format!("{base}/auth/session"));
        let response = session.header("cookie", cookie).send().await.unwrap();
        assert_eq!(response.status(), 200);
        response.json::<Value>().await.unwrap()["public_url"].take()
    };
    assert_eq!(session("").await, Value::Null, "before setup");
    service.set_first_password(PASSWORD).await.unwrap();
    let signed_in = cookie(&log_in(&base, PASSWORD).send().await.unwrap());
    (session(&signed_in).await, session("").await)
}

#[tokio::test]
async fn the_session_names_the_first_public_url_once_signed_in() {
    let two = public_url(&["https://a.example/", "https://b.example"]).await;
    assert_eq!(two, (json!("https://a.example"), Value::Null));

    let more_than_an_origin = public_url(&["https://user:secret@a.example:8443/app?q=1"]).await;
    assert_eq!(more_than_an_origin.0, json!("https://a.example:8443"));

    let none = public_url(&[]).await;
    assert_eq!(none, (Value::Null, Value::Null));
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

const NEW_PASSWORD: &str = "battery staple horse";
const RECOVERY: &str = "ABCDEFGHIJKLMNOP";
const ANN: PersonId = PersonId(1);

/// A server where Ann, the first person, and Bo have [`PASSWORD`], and Ann has a session.
struct TwoPeople {
    base: String,
    service: Service,
    dir: TempDir,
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
        service,
        dir,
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
    async fn change_password(&self, body: Value) -> Response {
        let request = Client::new().post(format!("{}/auth/password", self.base));
        let request = request.header("cookie", &self.anns_cookie).json(&body);
        request.send().await.unwrap()
    }

    async fn rename(&self, name: &str) -> Response {
        let request = Client::new().patch(format!("{}/auth/me", self.base));
        let request = request.header("cookie", &self.anns_cookie);
        request.json(&json!({ "name": name })).send().await.unwrap()
    }

    /// Everything about how to sign in that a refused change must leave alone.
    async fn stored(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT 'password ' || id || ' ' || coalesce(password_hash, '') FROM users \
             UNION ALL SELECT 'session ' || token_hash FROM sessions \
             UNION ALL SELECT 'codes ' || last_step FROM codes \
             UNION ALL SELECT 'recovery ' || code_hash FROM recovery_codes",
        )
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn changing_the_password_replaces_the_session_and_ends_the_persons_others() {
    let home = two_people().await;
    let base = &home.base;
    let anns_other = session_cookie_of(&home.service, ANN).await;
    let bos = session_cookie_of(&home.service, home.bo).await;
    let request = Client::new().post(format!("{base}/api-keys"));
    let key = json!({"name": "script", "scope": "read", "password": PASSWORD});
    let key = request.header("cookie", &home.anns_cookie).json(&key);
    let key: Value = key.send().await.unwrap().json().await.unwrap();
    sqlx::query(
        "INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
         VALUES (1, 'phone', 'localhost', x'00', '{}')",
    )
    .execute(&home.pool)
    .await
    .unwrap();
    turn_codes_on(home.dir.path(), &[RECOVERY]).await;
    let expires_at: String = sqlx::query_scalar(
        "UPDATE sessions SET expires_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 day') \
         WHERE user_id = 1 RETURNING expires_at",
    )
    .fetch_one(&home.pool)
    .await
    .unwrap();
    let body = json!({
        "password": PASSWORD,
        "new_password": NEW_PASSWORD,
        "code": app_code(SECRET, 0),
    });

    let changed = home.change_password(body).await;

    assert_eq!(changed.status(), 204);
    assert_eq!(items_with(base, &home.anns_cookie).await.status(), 401);
    assert_eq!(items_with(base, &cookie(&changed)).await.status(), 200);
    let kept: Vec<String> = sqlx::query_scalar("SELECT expires_at FROM sessions WHERE user_id = 1")
        .fetch_all(&home.pool)
        .await
        .unwrap();
    assert_eq!(kept, [expires_at]);
    assert_eq!(items_with(base, &anns_other).await.status(), 401);
    assert_eq!(items_with(base, &bos).await.status(), 200);
    let old = log_in_as(base, Some("Ann"), PASSWORD).await;
    problem(old, 401, "wrong_password").await;
    let new = json!({"name": "Ann", "password": NEW_PASSWORD, "code": app_code(SECRET, 1)});
    let new = Client::new().post(format!("{base}/auth/login")).json(&new);
    assert_eq!(new.send().await.unwrap().status(), 204);
    let passkeys: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM passkeys")
        .fetch_one(&home.pool)
        .await
        .unwrap();
    assert_eq!(passkeys, 1);
    let codes = home.service.codes_state(ANN).await.unwrap();
    assert_eq!((codes.on, codes.recovery_codes_left), (true, 1));
    let with_key = Client::new().get(format!("{base}/items"));
    let with_key = with_key.bearer_auth(key["token"].as_str().unwrap());
    assert_eq!(with_key.send().await.unwrap().status(), 200);
}

#[tokio::test]
async fn a_refused_password_change_changes_nothing() {
    let home = two_people().await;
    session_cookie_of(&home.service, ANN).await;
    turn_codes_on(home.dir.path(), &[RECOVERY]).await;
    let before = home.stored().await;

    let wrong = json!({"password": WRONG, "new_password": NEW_PASSWORD, "code": RECOVERY});
    problem(home.change_password(wrong).await, 401, "wrong_password").await;
    let no_code = json!({"password": PASSWORD, "new_password": NEW_PASSWORD});
    problem(home.change_password(no_code).await, 401, "code_required").await;
    let short = json!({"password": PASSWORD, "new_password": "too short", "code": RECOVERY});
    problem(home.change_password(short).await, 422, "validation").await;
    let unreadable = home
        .change_password(json!({ "password": [PASSWORD] }))
        .await;
    assert_eq!(unreadable.status(), 422);
    let said = unreadable.text().await.unwrap();
    assert!(!said.contains(PASSWORD), "{said}");

    assert_eq!(home.stored().await, before);
}

#[tokio::test]
async fn an_api_key_changes_neither_password_nor_name() {
    let home = two_people().await;
    let before = home.stored().await;
    let base = &home.base;
    let body = json!({"password": PASSWORD, "new_password": NEW_PASSWORD});

    let password = common::http().post(format!("{base}/auth/password"));
    let password = password.json(&body).send().await.unwrap();
    let name = common::http().patch(format!("{base}/auth/me"));
    let name = name.json(&json!({"name": "Cy"})).send().await.unwrap();

    problem(password, 403, "insufficient_scope").await;
    problem(name, 403, "insufficient_scope").await;
    assert_eq!(home.stored().await, before);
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

/// The `name_needed` of the session answer to a stranger.
async fn name_needed(base: &str) -> Value {
    let session = Client::new().get(format!("{base}/auth/session"));
    let response = session.send().await.unwrap();
    response.json::<Value>().await.unwrap()["name_needed"].take()
}

async fn log_in_as(base: &str, name: Option<&str>, password: &str) -> Response {
    let body = match name {
        Some(name) => json!({"name": name, "password": password}),
        None => json!({"password": password}),
    };
    let request = Client::new().post(format!("{base}/auth/login")).json(&body);
    request.send().await.unwrap()
}

async fn add_unjoined(pool: &SqlitePool, name: &str) {
    sqlx::query("INSERT INTO users (name, name_key) VALUES (?, ?)")
        .bind(name)
        .bind(name.to_lowercase())
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn while_one_person_has_a_password_no_name_is_needed() {
    let (base, _service, dir) = set_up().await;
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    add_unjoined(&db::connect_sqlite(&url).await.unwrap(), "Bo").await;

    assert_eq!(name_needed(&base).await, false);
    for name in [None, Some("Bo"), Some("nobody")] {
        let signed_in = log_in_as(&base, name, PASSWORD).await;

        assert_eq!(signed_in.status(), 204, "{name:?}");
        assert_eq!(person(&base, &cookie(&signed_in)).await["id"], 1);
    }
}

#[tokio::test]
async fn with_two_passwords_the_name_says_who_signs_in() {
    let home = two_people().await;

    assert_eq!(name_needed(&home.base).await, true);
    for (name, id) in [("ann", 1), (" ANN ", 1), ("Bo", home.bo.0)] {
        let signed_in = log_in_as(&home.base, Some(name), PASSWORD).await;

        assert_eq!(signed_in.status(), 204, "{name:?}");
        assert_eq!(person(&home.base, &cookie(&signed_in)).await["id"], id);
    }
}

#[tokio::test]
async fn every_miss_gets_the_same_answer_after_the_same_wait() {
    let home = two_people().await;
    let bos = session_cookie_of(&home.service, home.bo).await;
    let request = Client::new().post(format!("{}/auth/password", home.base));
    let change = json!({"password": PASSWORD, "new_password": NEW_PASSWORD});
    let changed = request.header("cookie", bos).json(&change).send().await;
    assert_eq!(changed.unwrap().status(), 204);
    add_unjoined(&home.pool, "Cy").await;
    let removed = add_person(home.dir.path(), "Di").await;
    sqlx::query("UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z' WHERE id = ?")
        .bind(removed.0)
        .execute(&home.pool)
        .await
        .unwrap();

    let mut answers = Vec::new();
    for (name, password) in [
        (None, PASSWORD),
        (Some("nobody"), PASSWORD),
        (Some("  "), PASSWORD),
        (Some("Cy"), PASSWORD),
        (Some("Di"), PASSWORD),
        (Some("Ann"), NEW_PASSWORD),
    ] {
        let started = Instant::now();
        let refused = log_in_as(&home.base, name, password).await;
        assert!(started.elapsed() >= Duration::from_secs(1), "{name:?}");
        let status = refused.status();
        let mut headers = refused.headers().clone();
        headers.remove("date");
        answers.push((status, headers, refused.bytes().await.unwrap()));
    }

    let (status, headers, body) = &answers[0];
    assert_eq!(*status, 401);
    assert!(!headers.contains_key("set-cookie"));
    assert_eq!(
        serde_json::from_slice::<Value>(body).unwrap()["code"],
        "wrong_password"
    );
    assert!(
        answers.iter().all(|answer| answer == &answers[0]),
        "{answers:?}"
    );
}
