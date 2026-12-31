//! The `reset-password` and `remove-person` commands and the first password from the environment, on the real binary.

#[path = "common/codes.rs"]
mod codes;
mod common;

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::{add_person, service};
use prince_inventory_core::PersonId;
use prince_inventory_server::db;
use prince_inventory_server::service::Service;
use sqlx::SqlitePool;

const VARIABLE: &str = "PRINCE_INVENTORY_ADMIN_PASSWORD";
const OLD: &str = "the old password";
const NEW: &str = "the new password";
const DEADLINE: Duration = Duration::from_secs(20);

fn database_url(dir: &Path) -> String {
    format!("sqlite://{}", dir.join("inventory.db").display())
}

fn binary(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prince-inventory"));
    command
        .current_dir(dir)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn server(dir: &Path) -> Command {
    let mut command = binary(dir);
    command
        .args([
            "--bind",
            "127.0.0.1:0",
            "--database-url",
            &database_url(dir),
        ])
        .arg("--attachments-dir")
        .arg(dir.join("server-attachments"));
    command
}

/// Runs to the end, killing a process that does not stop by itself.
fn finish(mut child: Child) -> Output {
    drop(child.stdin.take());
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > DEADLINE {
            child.kill().unwrap();
            panic!("the process did not stop");
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

fn reset(dir: &Path, input: &str) -> Output {
    reset_with(
        dir,
        &["--database-url", &database_url(dir), "reset-password"],
        input,
    )
}

fn reset_named(dir: &Path, name: &str, input: &str) -> Output {
    let url = database_url(dir);
    reset_with(
        dir,
        &["--database-url", &url, "reset-password", name],
        input,
    )
}

fn reset_with(dir: &Path, args: &[&str], input: &str) -> Output {
    let mut child = binary(dir).args(args).spawn().unwrap();
    let stdin = child.stdin.as_mut().unwrap();
    // A refusal can come before the password is read, which closes the pipe.
    if let Err(error) = stdin.write_all(input.as_bytes()) {
        assert_eq!(error.kind(), ErrorKind::BrokenPipe);
    }
    finish(child)
}

/// A server that has said it is listening; killed when dropped.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(mut command: Command) -> Running {
    let mut server = Running(command.spawn().unwrap());
    let output = BufReader::new(server.0.stdout.take().unwrap());
    let (listening, listens) = mpsc::channel();
    thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            if line.contains("listening") {
                let _ = listening.send(());
            }
        }
    });
    listens.recv_timeout(DEADLINE).expect("a listening server");
    server
}

/// The pool beside `common::service`, for what no service call shows.
async fn pool(dir: &Path) -> SqlitePool {
    db::connect_sqlite(&database_url(dir)).await.unwrap()
}

/// A service on the same database as a running server, with a directory of its own.
async fn beside_server(dir: &Path) -> Service {
    Service::open(pool(dir).await, dir.join("test-attachments")).unwrap()
}

async fn run_sql(dir: &Path, sql: &'static str) {
    sqlx::raw_sql(sql).execute(&pool(dir).await).await.unwrap();
}

async fn strings(dir: &Path, sql: &'static str) -> Vec<String> {
    sqlx::query_scalar(sql)
        .fetch_all(&pool(dir).await)
        .await
        .unwrap()
}

/// Ann and Bo, who can both sign in with [`OLD`].
async fn two_people() -> (Service, tempfile::TempDir, PersonId) {
    let (service, dir) = service().await;
    service.set_first_person("Ann", OLD).await.unwrap();
    let bo = add_person(dir.path(), "Bo").await;
    (service, dir, bo)
}

/// A session, a passkey, an API key and codes for Ann and for Bo.
async fn give_both_every_way_in(dir: &Path, bo: PersonId) {
    codes::turn_codes_on(dir, &["ABCDEFGHIJKLMNOP"]).await;
    codes::turn_codes_on_for(dir, bo, &["BCDEFGHIJKLMNOPA"]).await;
    run_sql(
        dir,
        "INSERT INTO sessions (token_hash, expires_at, user_id) \
             SELECT name, '9999', id FROM users; \
         INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
             SELECT id, name, 'localhost', CAST(name AS BLOB), '{}' FROM users; \
         INSERT INTO api_keys (name, scope, token_hash, user_id) \
             SELECT name || '''s tablet', 'read', name, id FROM users",
    )
    .await;
}

/// Every way in that has an owner, as `kind of name`.
async fn ways_in(dir: &Path) -> Vec<String> {
    strings(
        dir,
        "SELECT kind || ' of ' || users.name FROM \
             (SELECT 'codes' AS kind, user_id FROM codes \
              UNION ALL SELECT 'recovery code', user_id FROM recovery_codes \
              UNION ALL SELECT 'passkey', user_id FROM passkeys \
              UNION ALL SELECT 'session', user_id FROM sessions \
              UNION ALL SELECT 'key', user_id FROM api_keys WHERE user_id IS NOT NULL) \
         JOIN users ON users.id = user_id ORDER BY 1",
    )
    .await
}

async fn hashes(dir: &Path) -> Vec<String> {
    let sql = "SELECT IFNULL(password_hash, '') FROM users ORDER BY id";
    strings(dir, sql).await
}

#[tokio::test]
async fn with_two_passwords_the_name_cannot_be_left_out() {
    let (_service, dir, _bo) = two_people().await;
    let before = hashes(dir.path()).await;

    let output = reset(dir.path(), &format!("{NEW}\n"));

    assert!(!output.status.success(), "{output:?}");
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(said.contains("Ann") && said.contains("Bo"), "{said}");
    assert_eq!(hashes(dir.path()).await, before);
}

#[tokio::test]
async fn a_name_nobody_has_is_refused() {
    let (_service, dir, _bo) = two_people().await;
    let before = hashes(dir.path()).await;

    let output = reset_named(dir.path(), "Cy", &format!("{NEW}\n"));

    assert!(!output.status.success(), "{output:?}");
    let said = String::from_utf8(output.stderr).unwrap();
    assert!(said.contains("no person named 'Cy'"), "{said}");
    assert!(output.stdout.is_empty());
    assert_eq!(hashes(dir.path()).await, before);
}

#[tokio::test]
async fn a_reset_is_for_the_named_person_alone() {
    let (service, dir, bo) = two_people().await;
    give_both_every_way_in(dir.path(), bo).await;
    let unjoined = "INSERT INTO users (name, name_key) VALUES ('Cy', 'cy')";
    run_sql(dir.path(), unjoined).await;
    let bos_hash = hashes(dir.path()).await[1].clone();

    let output = reset_named(dir.path(), " ANN ", &format!("{NEW}\n"));

    assert!(output.status.success(), "{output:?}");
    // Every session ends, Bo's too.
    assert_eq!(
        ways_in(dir.path()).await,
        [
            "codes of Bo",
            "key of Ann",
            "key of Bo",
            "passkey of Bo",
            "recovery code of Bo"
        ]
    );
    assert_eq!(hashes(dir.path()).await[1], bos_hash);
    assert!(service.check_password(NEW).await.unwrap());
    let said = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = said.lines().map(str::trim).collect();
    let expected = [
        "Ann's tablet",
        "Ann (joined)",
        "Bo (joined)",
        "Cy (not joined)",
    ];
    for shown in expected {
        assert!(lines.contains(&shown), "{shown}: {said}");
    }
    assert!(!said.contains("Bo's tablet"), "{said}");
}

#[tokio::test]
async fn whose_password_it_replaces_is_said_before_it_is_read() {
    let (service, dir) = service().await;
    service.set_first_person("Ann", OLD).await.unwrap();
    let unjoined = "INSERT INTO users (name, name_key) VALUES ('Cy', 'cy')";
    run_sql(dir.path(), unjoined).await;
    let url = database_url(dir.path());
    let mut command = binary(dir.path());
    command.args(["--database-url", &url, "reset-password"]);
    let mut child = Running(command.spawn().unwrap());
    let output = BufReader::new(child.0.stdout.take().unwrap());
    let (said, says) = mpsc::channel();
    thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            let _ = said.send(line);
        }
    });

    // Standard input stays open and empty, so the process still waits for the password.
    let line = says
        .recv_timeout(DEADLINE)
        .expect("a line before the input");

    assert!(line.contains("password of Ann"), "{line}");
}

#[tokio::test]
async fn a_removed_person_is_brought_back_also_past_twenty() {
    let (service, dir) = service().await;
    service.set_first_person("Ann", OLD).await.unwrap();
    run_sql(
        dir.path(),
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 19) \
             INSERT INTO users (name, name_key) SELECT 'p' || i, 'p' || i FROM n; \
         INSERT INTO users (name, name_key, removed_at) VALUES ('Bo', 'bo', '2030-01-01')",
    )
    .await;

    let output = reset_named(dir.path(), "bo", &format!("{NEW}\n"));

    assert!(output.status.success(), "{output:?}");
    let able = "SELECT name FROM users \
                WHERE password_hash IS NOT NULL AND removed_at IS NULL ORDER BY name";
    assert_eq!(strings(dir.path(), able).await, ["Ann", "Bo"]);
}

fn remove(dir: &Path, name: &str) -> Output {
    let url = database_url(dir);
    let args = ["--database-url", &url, "remove-person", name];
    reset_with(dir, &args, "")
}

/// Every person, as `name`, with what they are.
async fn people(dir: &Path) -> Vec<String> {
    strings(
        dir,
        "SELECT name || IIF(password_hash IS NULL, '', ', password') \
             || IIF(removed_at IS NULL, '', ', removed') FROM users ORDER BY id",
    )
    .await
}

#[tokio::test]
async fn removing_a_person_deletes_their_ways_in_and_keeps_their_name() {
    let (_service, dir, bo) = two_people().await;
    give_both_every_way_in(dir.path(), bo).await;

    let output = remove(dir.path(), " BO ");

    assert!(output.status.success(), "{output:?}");
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("Bo is removed"), "{said}");
    assert_eq!(
        ways_in(dir.path()).await,
        [
            "codes of Ann",
            "key of Ann",
            "passkey of Ann",
            "recovery code of Ann",
            "session of Ann"
        ]
    );
    assert_eq!(people(dir.path()).await, ["Ann, password", "Bo, removed"]);
}

#[tokio::test]
async fn one_who_never_joined_and_wrote_nothing_is_gone() {
    let (service, dir) = service().await;
    service.set_first_person("Ann", OLD).await.unwrap();
    run_sql(
        dir.path(),
        "INSERT INTO users (name, name_key) VALUES ('Cy', 'cy'), ('Di', 'di'); \
         INSERT INTO comments (entity_type, entity_id, body, author_id) \
             SELECT 'item', 1, 'mine', id FROM users WHERE name = 'Di'",
    )
    .await;

    for name in ["Cy", "Di"] {
        let output = remove(dir.path(), name);
        assert!(output.status.success(), "{output:?}");
    }

    assert_eq!(people(dir.path()).await, ["Ann, password", "Di, removed"]);
}

#[tokio::test]
async fn a_removal_that_cannot_be_done_changes_nothing() {
    let (service, dir) = service().await;
    service.set_first_person("Ann", OLD).await.unwrap();
    run_sql(
        dir.path(),
        "INSERT INTO users (name, name_key) VALUES ('Cy', 'cy'); \
         INSERT INTO users (name, name_key, removed_at) VALUES ('Bo', 'bo', '2030-01-01')",
    )
    .await;
    let before = people(dir.path()).await;

    for (name, why) in [
        ("ann", "only person who can sign in"),
        ("Bo", "already been removed"),
        ("Di", "no person named 'Di'"),
    ] {
        let output = remove(dir.path(), name);

        assert!(!output.status.success(), "{name}: {output:?}");
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(said.contains(why), "{name}: {said}");
    }
    assert_eq!(people(dir.path()).await, before);
}

#[tokio::test]
async fn resets_while_the_server_runs() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();
    let pool = pool(dir.path()).await;
    sqlx::query("INSERT INTO sessions (token_hash, expires_at, user_id) VALUES ('a', '9999', 1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO api_keys (name, scope, token_hash) VALUES (?, 'read', 'b')")
        .bind("kitchen tablet")
        .execute(&pool)
        .await
        .unwrap();
    let mut running = start(server(dir.path()));

    let output = reset(dir.path(), &format!("{NEW}\n"));

    assert!(output.status.success(), "{output:?}");
    assert!(
        running.0.try_wait().unwrap().is_none(),
        "the server stopped"
    );
    assert!(service.check_password(NEW).await.unwrap());
    assert!(!service.check_password(OLD).await.unwrap());
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("kitchen tablet"), "{said}");
    assert!(!said.contains(NEW));
}

#[tokio::test]
async fn a_key_name_cannot_rewrite_the_list_of_keys() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();
    sqlx::query("INSERT INTO api_keys (name, scope, token_hash) VALUES (?, 'manage', 'b')")
        .bind("hidden\r\u{1b}[2K")
        .execute(&pool(dir.path()).await)
        .await
        .unwrap();

    let output = reset(dir.path(), &format!("{NEW}\n"));

    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("hidden"), "{said}");
    assert!(!said.contains(['\r', '\u{1b}']), "{said:?}");
}

#[tokio::test]
async fn what_a_key_name_would_hide_is_written_out() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();
    let pool = pool(dir.path()).await;
    let names = [
        "zero\u{200b}width",
        "right\u{202e}left",
        "two\nlines",
        "Åke's \"å\" tablet",
    ];
    for (name, hash) in names.into_iter().zip(["b", "c", "d", "e"]) {
        sqlx::query("INSERT INTO api_keys (name, scope, token_hash) VALUES (?, 'read', ?)")
            .bind(name)
            .bind(hash)
            .execute(&pool)
            .await
            .unwrap();
    }

    let output = reset(dir.path(), &format!("{NEW}\n"));

    let said = String::from_utf8(output.stdout).unwrap();
    for shown in [
        r"  zero\u{200b}width",
        r"  right\u{202e}left",
        r"  two\nlines",
        "  Åke's \"å\" tablet",
    ] {
        assert!(said.lines().any(|line| line == shown), "{shown}: {said:?}");
    }
}

#[tokio::test]
async fn a_database_from_a_newer_version_is_refused_in_a_sentence() {
    let (_service, dir) = service().await;
    sqlx::query(
        "INSERT INTO _sqlx_migrations \
         (version, description, success, checksum, execution_time) \
         VALUES (9999, 'from the future', TRUE, x'00', 0)",
    )
    .execute(&pool(dir.path()).await)
    .await
    .unwrap();
    let started = finish(server(dir.path()).spawn().unwrap());

    for output in [started, reset(dir.path(), &format!("{NEW}\n"))] {
        assert!(!output.status.success(), "{output:?}");
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(said.contains("made by a newer version"), "{said}");
        assert!(!said.contains("VersionMissing"), "{said}");
    }
}

#[test]
fn a_missing_database_is_refused() {
    let dir = tempfile::tempdir().unwrap();

    let output = reset(dir.path(), &format!("{NEW}\n"));

    assert!(!output.status.success());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn the_database_can_be_named_after_the_command() {
    let (service, dir) = service().await;
    let url = database_url(dir.path());

    let output = reset_with(
        dir.path(),
        &["reset-password", "--database-url", &url],
        &format!("{NEW}\n"),
    );

    assert!(output.status.success(), "{output:?}");
    assert!(service.check_password(NEW).await.unwrap());
}

#[tokio::test]
async fn a_line_ending_is_not_part_of_the_password() {
    let (service, dir) = service().await;
    for (ending, password) in [("\n", "ends with a newline"), ("\r\n", "ends the DOS way")] {
        let output = reset(dir.path(), &format!("{password}{ending}"));

        assert!(output.status.success(), "{output:?}");
        assert!(service.check_password(password).await.unwrap());
    }
}

#[tokio::test]
async fn a_short_password_is_refused() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();

    let output = reset(dir.path(), "too short\n");

    assert!(!output.status.success());
    assert!(service.check_password(OLD).await.unwrap());
}

#[test]
fn an_empty_or_short_password_variable_stops_the_server() {
    for value in ["", "sh0rt-s3cre"] {
        let dir = tempfile::tempdir().unwrap();

        let output = finish(server(dir.path()).env(VARIABLE, value).spawn().unwrap());

        assert!(!output.status.success());
        let said = [output.stdout, output.stderr].concat();
        let said = String::from_utf8(said).unwrap();
        assert!(said.contains(VARIABLE), "{said}");
        assert!(value.is_empty() || !said.contains(value), "{said}");
    }
}

#[tokio::test]
async fn the_password_variable_makes_a_person_named_admin() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = server(dir.path());
    command.env(VARIABLE, NEW);

    let _server = start(command);

    let service = beside_server(dir.path()).await;
    assert!(service.check_password(NEW).await.unwrap());
    let session = service.start_session().await.unwrap();
    let person = service.session_person(&session).await.unwrap();
    assert_eq!(person.unwrap().name, "admin");
}

#[tokio::test]
async fn the_password_variable_is_ignored_once_a_password_is_set() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();

    for value in [NEW, ""] {
        let mut command = server(dir.path());
        command.env(VARIABLE, value);
        let _server = start(command);

        assert!(service.check_password(OLD).await.unwrap());
    }
}

/// Runs the server without logging until it has said something on standard error.
fn start_quiet(dir: &Path) -> (Running, String) {
    let mut command = server(dir);
    command.env("RUST_LOG", "off");
    let mut server = Running(command.spawn().unwrap());
    let output = BufReader::new(server.0.stderr.take().unwrap());
    let (said, says) = mpsc::channel();
    thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            let _ = said.send(line);
        }
    });
    let line = says
        .recv_timeout(DEADLINE)
        .expect("a line on standard error");
    (server, line)
}

#[tokio::test]
async fn the_setup_token_printed_at_start_sets_the_password() {
    let dir = tempfile::tempdir().unwrap();
    let (_server, line) = start_quiet(dir.path());
    let url = line
        .split_whitespace()
        .find(|word| word.starts_with("http"));
    let token = line.split_whitespace().next_back().unwrap();

    let body = serde_json::json!({"token": token, "name": "Ann", "password": NEW});
    let setup = reqwest::Client::new().post(url.unwrap()).json(&body);
    let response = setup.send().await.unwrap();

    assert_eq!(response.status(), 204, "{line}");
    let service = beside_server(dir.path()).await;
    assert!(service.check_password(NEW).await.unwrap());
}

#[tokio::test]
async fn no_setup_token_is_printed_once_a_password_is_set() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();

    let mut server = start(server(dir.path()));
    server.0.kill().unwrap();
    let mut said = String::new();
    let mut errors = server.0.stderr.take().unwrap();
    errors.read_to_string(&mut said).unwrap();

    assert!(!said.contains("setup token"), "{said}");
}

#[test]
fn help_does_not_show_the_password() {
    let dir = tempfile::tempdir().unwrap();

    let output = finish(
        binary(dir.path())
            .arg("--help")
            .env(VARIABLE, NEW)
            .spawn()
            .unwrap(),
    );

    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("reset-password"), "{help}");
    assert!(!help.contains(NEW) && !help.contains(VARIABLE), "{help}");
}

#[tokio::test]
async fn a_reset_turns_codes_off() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();
    codes::turn_codes_on(dir.path(), &["ABCDEFGHIJKLMNOP"]).await;

    let output = reset(dir.path(), &format!("{NEW}\n"));

    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("codes are off"), "{said}");
    let pool = pool(dir.path()).await;
    let left = "SELECT (SELECT COUNT(*) FROM codes) + (SELECT COUNT(*) FROM recovery_codes)";
    let left: i64 = sqlx::query_scalar(left).fetch_one(&pool).await.unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_reset_removes_every_passkey() {
    let (service, dir) = service().await;
    service.set_first_password(OLD).await.unwrap();
    let pool = pool(dir.path()).await;
    sqlx::query(
        "INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
         VALUES (1, 'intruder', 'localhost', x'01', '{}')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let output = reset(dir.path(), &format!("{NEW}\n"));

    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("passkeys are removed"), "{said}");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM passkeys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
