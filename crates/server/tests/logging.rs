//! What the real server writes to its log.

#[path = "common/codes.rs"]
mod codes;
mod common;
#[path = "common/passkeys.rs"]
mod passkeys;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use codes::{SECRET, app_code, turn_codes_on, wrong_code};
use common::{http, service};
use prince_inventory_core::{AttachmentTarget, ItemDraft};
use prince_inventory_server::db;
use reqwest::{Client, StatusCode, header};
use serde_json::json;
use tokio::task::JoinSet;

const PASSWORD: &str = "correct horse battery";
const WRONG: &str = "incorrect horse";
const DEADLINE: Duration = Duration::from_secs(20);

/// The binary on the database of [`service`], with `server-attachments` as its directory; killed
/// when dropped.
struct Server {
    child: Child,
    lines: mpsc::Receiver<String>,
    /// The URL of the API.
    base: String,
    /// What it logged before it said it was listening.
    startup: Vec<String>,
}

impl Server {
    fn start(dir: &Path) -> Self {
        let url = format!("sqlite://{}", dir.join("inventory.db").display());
        let mut child = Command::new(env!("CARGO_BIN_EXE_prince-inventory"))
            .args(["--bind", "127.0.0.1:0", "--database-url", &url])
            .arg("--attachments-dir")
            .arg(dir.join("server-attachments"))
            .current_dir(dir)
            .env_clear()
            .env("NO_COLOR", "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (said, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = said.send(line);
            }
        });
        let mut server = Self {
            child,
            lines,
            base: String::new(),
            startup: Vec::new(),
        };
        loop {
            let line = server
                .lines
                .recv_timeout(DEADLINE)
                .expect("a listening server");
            if let Some((_, address)) = line.split_once("local_addr=") {
                server.base = format!("http://{address}/api/v1");
                return server;
            }
            server.startup.push(line);
        }
    }

    /// The token it prints while no password is set.
    fn setup_token(&mut self) -> String {
        let errors = self.child.stderr.take().unwrap();
        let (said, says) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(errors).lines().map_while(Result::ok) {
                let _ = said.send(line);
            }
        });
        let line = says.recv_timeout(DEADLINE).expect("the setup token");
        line.split_whitespace().next_back().unwrap().to_owned()
    }

    /// Stops the server and returns what it has logged since it said it was listening.
    fn stop(mut self) -> Vec<String> {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
        self.lines.iter().collect()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn log_in(base: &str, password: &str) -> StatusCode {
    let body = json!({ "password": password });
    let request = Client::new().post(format!("{base}/auth/login")).json(&body);
    request.send().await.unwrap().status()
}

/// Sends more wrong passwords at once than can wait, and returns the answers.
async fn flood(base: &str) -> Vec<StatusCode> {
    let mut guesses = JoinSet::new();
    for _ in 0..12 {
        let base = base.to_owned();
        guesses.spawn(async move { log_in(&base, WRONG).await });
    }
    guesses.join_all().await
}

#[tokio::test]
async fn only_the_guesses_that_get_a_turn_are_logged() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let server = Server::start(dir.path());

    let answers = flood(&server.base).await;

    let checked = answers.iter().filter(|s| **s == StatusCode::UNAUTHORIZED);
    let checked = checked.count();
    assert!(checked > 0, "{answers:?}");
    assert!(answers.contains(&StatusCode::SERVICE_UNAVAILABLE));
    let log = server.stop();
    assert_eq!(log.len(), checked, "{log:#?}");
    let warned = |line: &String| line.contains(" WARN ") && line.ends_with("wrong password");
    assert!(log.iter().all(warned), "{log:#?}");
    assert!(!log.join("\n").contains(WRONG));
}

#[tokio::test]
async fn setup_and_sign_ins_are_logged_without_their_secrets() {
    let (_service, dir) = service().await;
    let mut server = Server::start(dir.path());
    let token = server.setup_token();
    let set_up = async |token: &str| {
        let body = json!({ "token": token, "name": "Ann", "password": PASSWORD });
        let url = format!("{}/auth/setup", server.base);
        let request = Client::new().post(url).json(&body);
        request.send().await.unwrap().status()
    };

    assert_eq!(set_up("not the token").await, StatusCode::UNAUTHORIZED);
    assert_eq!(set_up(&token).await, StatusCode::NO_CONTENT);
    assert_eq!(log_in(&server.base, PASSWORD).await, StatusCode::NO_CONTENT);

    let log = server.stop().join("\n");
    for event in [
        "wrong setup token",
        "the first password is set",
        "signed in by first-run setup",
        "signed in with the password",
    ] {
        assert!(log.contains(event), "{event}: {log}");
    }
    for secret in [PASSWORD, "not the token", &token] {
        assert!(!log.contains(secret), "{log}");
    }
}

#[tokio::test]
async fn a_join_and_a_removal_are_logged_without_the_links_token() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();
    let server = Server::start(dir.path());
    let post = async |path: &str, body: serde_json::Value| {
        let request = Client::new().post(format!("{}/{path}", server.base));
        let request = request.header(header::COOKIE, format!("pinv_session={session}"));
        request.json(&body).send().await.unwrap()
    };
    let added = post("people", json!({ "name": "Bo", "password": PASSWORD })).await;
    let added: serde_json::Value = added.json().await.unwrap();
    let token = added["token"].as_str().unwrap();
    let asked = post("auth/join/name", json!({ "token": token })).await;
    assert_eq!(asked.status(), StatusCode::OK);
    let join = json!({ "token": token, "password": PASSWORD });
    let joined = post("auth/join", join.clone()).await;
    assert_eq!(joined.status(), StatusCode::NO_CONTENT);
    let again = post("auth/join", join).await;
    assert_eq!(again.status(), StatusCode::UNAUTHORIZED);
    // Joining ended the session the request came with.
    let session = service.start_session().await.unwrap();
    let request = Client::new().post(format!("{}/people/2/remove", server.base));
    let request = request.header(header::COOKIE, format!("pinv_session={session}"));
    let removed = request.json(&json!({ "password": PASSWORD })).send().await;
    assert_eq!(removed.unwrap().status(), StatusCode::NO_CONTENT);

    let log = server.stop().join("\n");

    for event in ["person added", "joined by a link", "person removed"] {
        assert!(log.contains(event), "{event}: {log}");
    }
    assert!(!log.contains(token), "{log}");
}

#[tokio::test]
async fn codes_are_logged_as_events_without_the_codes() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let typed = [
        "aaaa-bbbb-cccc-dddd",
        "eeee-ffff-gggg-hhhh",
        "iiii-jjjj-kkkk-llll",
    ];
    let stored = typed.map(|code| code.replace('-', "").to_uppercase());
    turn_codes_on(dir.path(), &stored.each_ref().map(String::as_str)).await;
    // One wrong code short of the lock.
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    sqlx::query("UPDATE codes SET wrong_in_a_row = 9")
        .execute(&pool)
        .await
        .unwrap();
    let server = Server::start(dir.path());
    let log_in = async |code: &str| {
        let body = json!({ "password": PASSWORD, "code": code });
        let url = format!("{}/auth/login", server.base);
        Client::new().post(url).json(&body).send().await.unwrap()
    };
    let (wrong, right) = (wrong_code(SECRET), app_code(SECRET, 0));

    assert_eq!(log_in(&wrong).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(log_in(&right).await.status(), StatusCode::UNAUTHORIZED);
    let signed_in = log_in(typed[0]).await;
    assert_eq!(signed_in.status(), StatusCode::NO_CONTENT);
    let cookie = signed_in.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    // The second asks for a name that is taken, so its recovery code is not used.
    let mut created = Vec::new();
    for code in &typed[1..] {
        let draft = json!({"name": "tablet", "scope": "read", "password": PASSWORD, "code": code});
        let request = Client::new().post(format!("{}/api-keys", server.base));
        let request = request.header(header::COOKIE, &cookie).json(&draft);
        created.push(request.send().await.unwrap().status());
    }
    assert_eq!(created, [StatusCode::CREATED, StatusCode::CONFLICT]);
    let change = async |path: &str, body: serde_json::Value| {
        let request = Client::new().post(format!("{}/{path}", server.base));
        let request = request.header(header::COOKIE, &cookie).json(&body);
        request.send().await.unwrap()
    };
    let with = |code: &str| json!({"password": PASSWORD, "code": code});
    let replaced = change("auth/codes/recovery", with(typed[2])).await;
    let replaced: serde_json::Value = replaced.json().await.unwrap();
    let new_code = replaced["recovery_codes"][0].as_str().unwrap();
    let off = change("auth/codes/off", with(new_code)).await;
    assert_eq!(off.status(), StatusCode::NO_CONTENT);
    let off_again = change("auth/codes/off", json!({"password": PASSWORD})).await;
    assert_eq!(off_again.status(), StatusCode::NO_CONTENT);
    let started = change("auth/codes/start", json!({"password": PASSWORD})).await;
    let started: serde_json::Value = started.json().await.unwrap();
    let base32 = started["secret"].as_str().unwrap();
    let secret = totp_rs::Secret::try_from_base32(base32).unwrap();
    let first_wrong = wrong_code(secret.as_bytes());
    let first = app_code(secret.as_bytes(), 0);
    let refused = change("auth/codes", json!({"code": first_wrong})).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    let on = change("auth/codes", json!({"code": first})).await;
    let on: serde_json::Value = on.json().await.unwrap();
    let shown = on["recovery_codes"][0].as_str().unwrap();

    let log = server.stop();
    let count = |event: &str| log.iter().filter(|line| line.contains(event)).count();
    for (event, times) in [
        ("wrong code, after the right password", 1),
        ("codes locked after too many wrong codes", 1),
        ("codes are locked, and the password is known", 1),
        ("recovery code used", 4),
        ("recovery codes replaced", 1),
        ("codes turned off", 1),
        ("wrong first code for a new secret", 1),
        ("codes turned on", 1),
    ] {
        assert_eq!(count(event), times, "{event}: {log:#?}");
    }
    // Without the times, whose digits could be a code's by chance.
    let said: String = log
        .iter()
        .filter_map(|line| line.split_once(' '))
        .map(|(_, said)| said)
        .collect();
    let secrets = [
        PASSWORD,
        &wrong,
        &right,
        &first_wrong,
        &first,
        base32,
        new_code,
        shown,
    ];
    for secret in secrets
        .into_iter()
        .chain(typed)
        .chain(stored.iter().map(String::as_str))
    {
        assert!(!said.contains(secret), "{secret}: {log:#?}");
    }
}

#[tokio::test]
async fn a_created_and_a_revoked_api_key_are_logged_on_one_line_each() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let server = Server::start(dir.path());
    let body = json!({ "password": PASSWORD });
    let signed_in = Client::new()
        .post(format!("{}/auth/login", server.base))
        .json(&body)
        .send()
        .await
        .unwrap();
    let cookie = signed_in.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let keys = format!("{}/api-keys", server.base);
    let draft = json!({ "name": "tablet\nforged line", "scope": "manage", "password": PASSWORD });

    let created = Client::new()
        .post(&keys)
        .header(header::COOKIE, &cookie)
        .json(&draft)
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let created: serde_json::Value = created.json().await.unwrap();
    let revoked = Client::new()
        .delete(format!("{keys}/{}", created["key"]["id"]))
        .header(header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);

    let log = server.stop();
    for event in ["API key created", "API key revoked"] {
        let line = log.iter().find(|line| line.contains(event));
        let line = line.unwrap_or_else(|| panic!("{event}: {log:#?}"));
        assert!(line.contains(r#"name="tablet\nforged line""#), "{line}");
        assert!(line.contains("scope=manage"), "{line}");
    }
    let log = log.join("\n");
    assert!(!log.contains(created["token"].as_str().unwrap()), "{log}");
    let (_, session) = cookie.split_once('=').unwrap();
    assert!(!log.contains(session), "{log}");
}

#[tokio::test]
async fn a_passkey_is_logged_when_added_used_and_removed_on_one_line_each() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let cookie = passkeys::session(&service).await;
    let server = Server::start(dir.path());
    let site = passkeys::Site::local(&server.base);
    let mut device = passkeys::Device::new();
    let name = "tablet\nforged line";

    let added = passkeys::add_passkey(&server.base, &site, &cookie, &mut device, name).await;
    let signed_in = passkeys::sign_in(&server.base, &site, &mut device).await;
    assert_eq!(signed_in.status(), StatusCode::NO_CONTENT);
    let cookie = signed_in.headers()[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap().to_owned();
    let url = format!("{}/auth/passkeys/{}", server.base, added["id"]);
    let request = Client::new().delete(url).header(header::COOKIE, &cookie);
    let removed = request.send().await.unwrap();
    assert_eq!(removed.status(), StatusCode::NO_CONTENT);

    let log = server.stop();
    for event in [
        "passkey added",
        "passkey removed",
        "signed in with a passkey",
    ] {
        let line = log.iter().find(|line| line.contains(event));
        let line = line.unwrap_or_else(|| panic!("{event}: {log:#?}"));
        assert!(line.contains(r#"name="tablet\nforged line""#), "{line}");
    }
}

#[tokio::test]
async fn a_refused_passkey_is_not_logged() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let cookie = passkeys::session(&service).await;
    let server = Server::start(dir.path());
    let site = passkeys::Site::local(&server.base);
    let base = &server.base;
    let started = passkeys::start_adding(base, &site, &cookie, "phone", None).await;
    let options = passkeys::options(started).await;
    let mut forged = passkeys::Device::new().make(&site, &options);
    // An attestation whose authenticator data is one byte, which `webauthn-rs` logs as an error.
    forged["response"]["attestationObject"] = "o2NmbXRkbm9uZWdhdHRTdG10oGhhdXRoRGF0YUEA".into();

    let refused = passkeys::finish_adding(base, &site, &cookie, &forged).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    assert_eq!(server.stop(), Vec::<String>::new());
}

#[tokio::test]
async fn a_passkey_whose_counter_did_not_rise_is_logged() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let cookie = passkeys::session(&service).await;
    let server = Server::start(dir.path());
    let site = passkeys::Site::local(&server.base);
    let mut device = passkeys::Device::new();

    passkeys::add_passkey(&server.base, &site, &cookie, &mut device, "phone").await;
    let first = passkeys::sign_in(&server.base, &site, &mut device).await;
    assert_eq!(first.status(), StatusCode::NO_CONTENT);

    // Raise the stored counter past what the device sends next so a fresh challenge sees a drop.
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    let updated = sqlx::query(
        "UPDATE passkeys SET counter = 10, \
         credential = replace(credential, '\"counter\":1', '\"counter\":10')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(updated.rows_affected(), 1);
    let stored: String = sqlx::query_scalar("SELECT credential FROM passkeys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(stored.contains("\"counter\":10"), "{stored}");
    pool.close().await;

    let refused = passkeys::sign_in(&server.base, &site, &mut device).await;
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);

    let log = server.stop();
    let warning = "passkey refused: its counter did not rise, so it may be copied";
    assert!(
        log.iter()
            .any(|line| line.contains(warning) && line.contains(r#"name="phone""#)),
        "{log:#?}"
    );
}

#[tokio::test]
async fn files_missing_at_startup_are_counted_in_a_warning() {
    let (service, dir) = service().await;
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let target = AttachmentTarget::Item(item.id);
    // The files are in the directory of `service`, not in the server's. Two share one.
    for content in ["manual", "manual", "receipt"] {
        service
            .attach(target, "a.txt", "text/plain", content.into())
            .await
            .unwrap();
    }

    let server = Server::start(dir.path());

    let said = server.startup.join("\n");
    assert!(said.contains("WARN"), "{said}");
    assert!(
        said.contains("missing from the attachments directory"),
        "{said}"
    );
    assert!(said.contains("files=2"), "{said}");
}

#[tokio::test]
async fn a_failed_request_is_logged_with_its_cause() {
    let (service, dir) = service().await;
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let target = AttachmentTarget::Item(item.id);
    // Its file is in the directory of `service`, not in the server's.
    let attachment = service
        .attach(target, "a.txt", "text/plain", "manual".into())
        .await
        .unwrap();
    let server = Server::start(dir.path());
    let url = format!("{}/attachments/{}/content", server.base, attachment.id.0);

    let answer = http().get(url).send().await.unwrap();

    assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let log = server.stop().join("\n");
    assert!(log.contains("request failed error=Os"), "{log}");
}
