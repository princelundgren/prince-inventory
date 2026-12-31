//! The `reset-password` command and the first password from the environment, on the real binary.

#[path = "common/codes.rs"]
mod codes;
mod common;

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use common::service;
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
