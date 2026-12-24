use std::path::Path;
use std::process::Stdio;

use serde_json::Value;
use tempfile::TempDir;
use tokio::process::Command;

use crate::common::{TEST_KEY, http};

/// The built `pinv`, pointed at one server with the test key and an empty config folder.
pub struct Pinv {
    url: String,
    config_home: TempDir,
}

pub struct Run {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Pinv {
    pub fn new(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            config_home: tempfile::tempdir().unwrap(),
        }
    }

    /// The folder `XDG_CONFIG_HOME` names.
    #[allow(dead_code)]
    pub fn config_home(&self) -> &Path {
        self.config_home.path()
    }

    /// The binary with its environment set and standard input closed.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pinv"));
        command
            .args(args)
            .env("PINV_URL", &self.url)
            .env("PINV_TOKEN", TEST_KEY)
            .env("XDG_CONFIG_HOME", self.config_home.path())
            .stdin(Stdio::null());
        command
    }

    pub async fn run(&self, args: &[&str]) -> Run {
        let output = self.command(args).output().await.unwrap();
        Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

/// The JSON a successful run of `args` prints.
#[allow(dead_code)]
pub async fn json_of(pinv: &Pinv, args: &[&str]) -> Value {
    let run = pinv.run(&[args, &["--json"]].concat()).await;
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{args:?}");
    serde_json::from_str(&run.stdout).unwrap()
}

/// Sends each planned request as it stands, `{id}` being the item the first of them creates.
#[allow(dead_code)]
pub async fn send_plan(root: &str, plan: &Value) {
    let mut id = String::new();
    for request in plan["requests"].as_array().unwrap() {
        let method = request["method"].as_str().unwrap().parse().unwrap();
        let path = request["path"].as_str().unwrap().replace("{id}", &id);
        let mut send = http().request(method, format!("{root}{path}"));
        if let Some(body) = request.get("body") {
            send = send.json(body);
        }
        let response = send.send().await.unwrap();
        assert!(response.status().is_success(), "{request}");
        if path == "/api/v1/items" {
            id = response.json::<Value>().await.unwrap()["id"].to_string();
        }
    }
}
