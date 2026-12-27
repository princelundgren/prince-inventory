//! What the real server writes to its log.

mod common;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use common::{http, service};
use prince_inventory_core::{AttachmentTarget, ItemDraft};
use reqwest::{Client, StatusCode};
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
            .stderr(Stdio::null())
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
        }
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
async fn a_refused_sign_in_writes_nothing() {
    let (service, dir) = service().await;
    service.set_first_password(PASSWORD).await.unwrap();
    let server = Server::start(dir.path());

    let answers = flood(&server.base).await;

    assert!(answers.contains(&StatusCode::SERVICE_UNAVAILABLE));
    let log = server.stop();
    assert!(log.is_empty(), "{log:#?}");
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
