//! The notice that a newer `pinv` has been released.

use std::ffi::OsString;
use std::fs;
use std::io::{IsTerminal as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{ClientBuilder, header, redirect};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use crate::connection;

const LATEST_RELEASE: &str = "https://github.com/princelundgren/prince-inventory/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// How long a command that is done still waits for the answer.
const GRACE: Duration = Duration::from_millis(500);
const DAY: u64 = 24 * 60 * 60;
const CACHE_FILE: &str = "update.json";

/// A released version, `X.Y.Z`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version(u64, u64, u64);

impl Version {
    /// Only digits and two dots, since the version is printed.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            let plain = part.bytes().all(|byte| byte.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'));
            plain.then(|| part.parse::<u64>().ok()).flatten()
        });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// What is remembered between runs. Times are seconds since 1970.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Cache {
    /// When the release page was last asked.
    attempted: Option<u64>,
    /// When the notice was last printed.
    notified: Option<u64>,
    /// The version the release page last named.
    latest: Option<String>,
}

impl Cache {
    /// The cache in `folder`; a missing or damaged one is empty.
    fn read(folder: &Path) -> Self {
        fs::read(folder.join(CACHE_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Replaces the cache in `folder` in one step.
    fn write(&self, folder: &Path) -> std::io::Result<()> {
        fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(folder.join(CACHE_FILE))?;
        Ok(())
    }
}

/// Whether a day has passed since `then`. A clock set far back counts too.
fn is_due(then: Option<u64>, now: u64) -> bool {
    then.is_none_or(|then| now.abs_diff(then) >= DAY)
}

/// Where to ask for the latest release, and with what.
struct ReleasePage {
    url: String,
    http: ClientBuilder,
}

/// A check for a newer version that runs beside a command.
pub struct Check {
    cache_folder: PathBuf,
    current: Version,
    how_to_update: String,
    /// The release page's answer, when this run asked for it.
    answer: Option<oneshot::Receiver<Version>>,
}

/// Starts looking for a newer version, unless this run is not one to tell about it.
pub fn start(json: bool) -> Option<Check> {
    let env = |name: &str| std::env::var_os(name);
    let terminals = Terminals {
        stdout: std::io::stdout().is_terminal(),
        stderr: std::io::stderr().is_terminal(),
    };
    if !is_wanted(json, terminals, env) {
        return None;
    }
    let cache_folder = connection::xdg_folder(env, "XDG_CACHE_HOME", ".cache")?.join("pinv");
    let page = ReleasePage {
        url: LATEST_RELEASE.to_owned(),
        http: reqwest::Client::builder(),
    };
    let binary = std::env::current_exe()
        .and_then(fs::canonicalize)
        .unwrap_or_default();
    Check::begin(
        page,
        Version::parse(CURRENT)?,
        how_to_update(&binary),
        cache_folder,
        now(),
    )
}

/// Prints the notice, if there is one, to standard error.
pub async fn finish(check: Option<Check>) {
    let Some(check) = check else { return };
    if let Some(notice) = check.notice(now(), GRACE).await {
        // The command has succeeded; a notice that cannot be written does not change that.
        let _ = writeln!(std::io::stderr().lock(), "{notice}");
    }
}

/// Which outputs are terminals.
#[derive(Clone, Copy)]
struct Terminals {
    stdout: bool,
    stderr: bool,
}

/// Only for a person at a terminal who has not turned the check off.
fn is_wanted(json: bool, terminals: Terminals, env: impl Fn(&str) -> Option<OsString>) -> bool {
    !json
        && terminals.stdout
        && terminals.stderr
        && env("CI").is_none()
        && env("PINV_NO_UPDATE_CHECK").is_none_or(|value| value.is_empty())
        && connection::update_check_enabled(env)
}

/// How to update the program at `binary`, whose links have been followed.
fn how_to_update(binary: &Path) -> String {
    if binary.components().any(|part| part.as_os_str() == "Cellar") {
        "Update it with: brew upgrade pinv".to_owned()
    } else {
        format!("Get it at {LATEST_RELEASE}")
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Check {
    /// Asks the release page if a day has passed since the last attempt. `None` when nothing can
    /// be remembered, so that a cache that cannot be written does not mean a request every run.
    fn begin(
        page: ReleasePage,
        current: Version,
        how_to_update: String,
        cache_folder: PathBuf,
        now: u64,
    ) -> Option<Self> {
        let mut cache = Cache::read(&cache_folder);
        let mut answer = None;
        if is_due(cache.attempted, now) {
            cache.attempted = Some(now);
            cache.write(&cache_folder).ok()?;
            answer = Some(ask(page));
        }
        Some(Self {
            cache_folder,
            current,
            how_to_update,
            answer,
        })
    }

    /// The line to print, at most once a day. Waits at most `grace` for the answer, and records
    /// what it learned.
    async fn notice(self, now: u64, grace: Duration) -> Option<String> {
        let fetched = match self.answer {
            Some(answer) => tokio::time::timeout(grace, answer)
                .await
                .ok()
                .and_then(Result::ok),
            None => None,
        };
        let mut cache = Cache::read(&self.cache_folder);
        if let Some(fetched) = fetched {
            cache.latest = Some(fetched.to_string());
        }
        let newer = cache
            .latest
            .as_deref()
            .and_then(Version::parse)
            .filter(|latest| *latest > self.current && is_due(cache.notified, now));
        if newer.is_some() {
            cache.notified = Some(now);
        }
        if fetched.is_some() || newer.is_some() {
            cache.write(&self.cache_folder).ok()?;
        }
        newer.map(|newer| {
            format!(
                "pinv {newer} is available; this is {}. {}",
                self.current, self.how_to_update
            )
        })
    }
}

/// Asks on a thread of its own, which ends with the process. A runtime that is shut down waits for
/// a name lookup to return, and the command's must not.
fn ask(page: ReleasePage) -> oneshot::Receiver<Version> {
    let (send, receive) = oneshot::channel();
    // Without the thread there is no answer, which is how any other failure looks.
    let _ = std::thread::Builder::new().spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        let Ok(runtime) = runtime else { return };
        if let Some(version) = runtime.block_on(latest_version(page)) {
            // Nobody listens once the command is done waiting.
            let _ = send.send(version);
        }
    });
    receive
}

/// The version the release page redirects to.
async fn latest_version(page: ReleasePage) -> Option<Version> {
    let client = page
        .http
        .redirect(redirect::Policy::none())
        .user_agent(concat!("pinv/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()?;
    let answer = client.head(page.url).send().await.ok()?;
    if !answer.status().is_redirection() {
        return None;
    }
    let location = answer.headers().get(header::LOCATION)?.to_str().ok()?;
    let (_, version) = location.rsplit_once("/releases/tag/v")?;
    Version::parse(version)
}

#[cfg(test)]
mod tests;
