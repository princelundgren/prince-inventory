use std::path::Path;
use std::process::Stdio;

use tempfile::TempDir;
use tokio::process::Command;

use crate::common::TEST_KEY;

/// The built `pinv`, pointed at one server with the test key and an empty config folder.
pub struct Pinv {
    url: String,
    config_home: TempDir,
}

pub struct Run {
    pub code: Option<i32>,
    pub stdout: String,
    #[allow(dead_code)]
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
