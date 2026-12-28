use std::io::Read as _;
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Instant;

use tempfile::TempDir;

use super::*;

const NOW: u64 = 1_800_000_000;
/// For the tests that need the answer: the first request on a busy machine can take over [`GRACE`].
const LONG: Duration = Duration::from_secs(60);

/// A release page that answers every request with `head`, and hands over what it was sent.
fn page(head: String) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/releases/latest", listener.local_addr().unwrap());
    let (send, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let mut connection = connection.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                connection.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            send.send(String::from_utf8(request).unwrap()).unwrap();
            connection.write_all(head.as_bytes()).unwrap();
        }
    });
    (url, requests)
}

fn redirect_to(tag: &str) -> (String, mpsc::Receiver<String>) {
    page(format!(
        "HTTP/1.1 302 Found\r\nLocation: http://elsewhere.invalid/releases/tag/{tag}\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    ))
}

/// A server that hangs up on everyone.
fn broken_url() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || listener.incoming().for_each(drop));
    url
}

/// A check by version 0.3.1.
fn begin(url: &str, cache: &Path, now: u64) -> Option<Check> {
    let page = ReleasePage {
        url: url.to_owned(),
        // A proxy in the environment of whoever runs the tests would answer for the loopback page.
        http: reqwest::Client::builder().no_proxy(),
    };
    Check::begin(
        page,
        Version(0, 3, 1),
        "Do this.".to_owned(),
        cache.to_owned(),
        now,
    )
}

async fn notice_at(url: &str, cache: &TempDir, now: u64) -> Option<String> {
    begin(url, cache.path(), now)
        .unwrap()
        .notice(now, LONG)
        .await
}

async fn notice_for(tag: &str) -> Option<String> {
    let (url, _requests) = redirect_to(tag);
    notice_at(&url, &tempfile::tempdir().unwrap(), NOW).await
}

#[tokio::test]
async fn a_newer_version_is_announced_with_how_to_get_it() {
    assert_eq!(
        notice_for("v0.4.0").await.as_deref(),
        Some("pinv 0.4.0 is available; this is 0.3.1. Do this.")
    );
}

#[tokio::test]
async fn only_a_higher_version_is_newer() {
    for newer in ["v0.3.2", "v0.10.0", "v1.0.0"] {
        assert!(notice_for(newer).await.is_some(), "{newer}");
    }
    for not_newer in ["v0.3.1", "v0.3.0", "v0.2.9"] {
        assert_eq!(notice_for(not_newer).await, None, "{not_newer}");
    }
}

#[tokio::test]
async fn a_tag_that_is_not_a_plain_version_is_ignored() {
    for tag in [
        "0.4.0",
        "v0.4",
        "v0.4.0.1",
        "v0.4.0-rc.1",
        "v0.4.0+build",
        "v00.4.0",
        "v+1.4.0",
        "v0.4.",
        "v0.4.0/",
        "v0.4.0?x=1",
        "v99999999999999999999.0.0",
        "nightly",
    ] {
        assert_eq!(notice_for(tag).await, None, "{tag}");
    }
}

#[tokio::test]
async fn only_a_redirect_names_a_version() {
    let (url, _requests) = page(
        "HTTP/1.1 200 OK\r\nLocation: /releases/tag/v9.0.0\r\nContent-Length: 0\r\n\r\n".to_owned(),
    );

    let notice = notice_at(&url, &tempfile::tempdir().unwrap(), NOW).await;

    assert_eq!(notice, None);
}

#[tokio::test]
async fn the_page_is_asked_and_the_notice_printed_once_a_day() {
    let (url, requests) = redirect_to("v0.4.0");
    let cache = tempfile::tempdir().unwrap();

    assert!(notice_at(&url, &cache, NOW).await.is_some());
    assert_eq!(notice_at(&url, &cache, NOW + DAY - 1).await, None);
    assert_eq!(requests.try_iter().count(), 1);
    assert!(notice_at(&url, &cache, NOW + DAY).await.is_some());
    assert_eq!(requests.try_iter().count(), 1);
}

#[tokio::test]
async fn a_clock_set_back_by_a_day_does_not_silence_the_notice() {
    let (url, requests) = redirect_to("v0.4.0");
    let cache = tempfile::tempdir().unwrap();
    notice_at(&url, &cache, NOW).await;

    assert_eq!(notice_at(&url, &cache, NOW - DAY + 1).await, None);
    assert!(notice_at(&url, &cache, NOW - DAY).await.is_some());
    assert_eq!(requests.try_iter().count(), 2);
}

#[tokio::test]
async fn a_version_seen_before_is_announced_when_the_page_cannot_be_reached() {
    let (url, _requests) = redirect_to("v0.4.0");
    let cache = tempfile::tempdir().unwrap();
    notice_at(&url, &cache, NOW).await;

    let later = notice_at(&broken_url(), &cache, NOW + DAY).await;

    assert!(later.unwrap().starts_with("pinv 0.4.0 is available"));
}

#[tokio::test]
async fn an_attempt_that_fails_is_silent_and_counts_for_the_day() {
    let cache = tempfile::tempdir().unwrap();
    assert_eq!(notice_at(&broken_url(), &cache, NOW).await, None);
    let (url, requests) = redirect_to("v0.4.0");

    assert_eq!(notice_at(&url, &cache, NOW + 1).await, None);

    assert_eq!(requests.try_iter().count(), 0);
}

#[tokio::test]
async fn a_server_that_hangs_delays_no_longer_than_the_grace() {
    // Takes the connection into its backlog and never answers.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let cache = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let check = begin(&url, cache.path(), NOW).unwrap();
    let begun = started.elapsed();

    let notice = check.notice(NOW, GRACE).await;

    assert_eq!(notice, None);
    assert!(begun < GRACE, "{begun:?}");
    // Timing: the margin over the grace is for a loaded machine.
    let waited = started.elapsed();
    assert!(waited >= GRACE && waited < GRACE * 4, "{waited:?}");
}

#[tokio::test]
async fn the_request_is_a_head_with_the_version_and_nothing_of_the_inventory() {
    let (url, requests) = redirect_to("v0.4.0");

    notice_at(&url, &tempfile::tempdir().unwrap(), NOW).await;

    let request = requests.try_recv().unwrap().to_lowercase();
    assert!(
        request.starts_with("head /releases/latest http/1.1\r\n"),
        "{request}"
    );
    let agent = format!("\r\nuser-agent: pinv/{CURRENT}\r\n");
    assert!(request.contains(&agent), "{request}");
    for unwanted in ["authorization", "cookie", "pinv_", "/api/"] {
        assert!(!request.contains(unwanted), "{request}");
    }
}

#[tokio::test]
async fn a_damaged_cache_is_replaced() {
    let (url, _requests) = redirect_to("v0.4.0");
    let cache = tempfile::tempdir().unwrap();
    fs::write(cache.path().join(CACHE_FILE), "{\"attempted\": ").unwrap();

    assert!(notice_at(&url, &cache, NOW).await.is_some());
    assert_eq!(Cache::read(cache.path()).latest.as_deref(), Some("0.4.0"));
}

#[tokio::test]
async fn a_cached_version_that_is_not_plain_is_not_printed() {
    let cache = tempfile::tempdir().unwrap();
    let stored = format!(r#"{{"attempted": {NOW}, "latest": "9.0.0\u001b[2J"}}"#);
    fs::write(cache.path().join(CACHE_FILE), stored).unwrap();

    assert_eq!(notice_at(&broken_url(), &cache, NOW).await, None);
}

#[test]
fn a_cache_that_cannot_be_written_means_no_check() {
    let (url, requests) = redirect_to("v0.4.0");
    let dir = tempfile::tempdir().unwrap();
    let in_the_way = dir.path().join("pinv");
    fs::write(&in_the_way, "a file where the folder should be").unwrap();

    assert!(begin(&url, &in_the_way, NOW).is_none());
    assert_eq!(requests.try_iter().count(), 0);
}

#[test]
fn only_a_person_at_a_terminal_who_has_not_turned_it_off_is_told() {
    let home = tempfile::tempdir().unwrap();
    let both = Terminals {
        stdout: true,
        stderr: true,
    };
    let wanted_at = |json, terminals, name: &str, value: &str| {
        is_wanted(json, terminals, |asked| {
            if asked == name {
                Some(value.into())
            } else {
                (asked == "HOME").then(|| home.path().into())
            }
        })
    };

    let wanted = |name: &str, value: &str| wanted_at(false, both, name, value);

    assert!(wanted("", ""));
    assert!(!wanted_at(true, both, "", ""), "--json");
    let piped = Terminals {
        stdout: false,
        ..both
    };
    assert!(!wanted_at(false, piped, "", ""), "output into a pipe");
    let logged = Terminals {
        stderr: false,
        ..both
    };
    assert!(!wanted_at(false, logged, "", ""), "errors into a file");
    assert!(!wanted("CI", ""), "CI, even if empty");
    assert!(!wanted("PINV_NO_UPDATE_CHECK", "0"));
    assert!(wanted("PINV_NO_UPDATE_CHECK", ""));
    fs::create_dir_all(home.path().join(".config/pinv")).unwrap();
    let config = home.path().join(".config/pinv/config.toml");
    fs::write(config, "update_check = false").unwrap();
    assert!(!wanted("", ""), "config");
}

#[test]
fn only_a_binary_under_cellar_is_updated_with_homebrew() {
    let how = |binary: &str| how_to_update(Path::new(binary));

    assert_eq!(
        how("/opt/homebrew/Cellar/pinv/0.3.1/bin/pinv"),
        "Update it with: brew upgrade pinv"
    );
    for elsewhere in ["/usr/local/bin/pinv", "/home/a/Cellarette/pinv", ""] {
        assert_eq!(
            how(elsewhere),
            "Get it at https://github.com/princelundgren/prince-inventory/releases/latest"
        );
    }
}
