//! The first password from the environment, on the real binary.

mod common;

use std::io::{BufRead, BufReader};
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
async fn the_password_variable_sets_the_first_password() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = server(dir.path());
    command.env(VARIABLE, NEW);

    let _server = start(command);

    let service = beside_server(dir.path()).await;
    assert!(service.check_password(NEW).await.unwrap());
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
    assert!(help.contains("--database-url"), "{help}");
    assert!(!help.contains(NEW) && !help.contains(VARIABLE), "{help}");
}
