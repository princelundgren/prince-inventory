mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::fs;
use std::process::Stdio;

use cli::Pinv;
use common::serve;

fn root(base: &str) -> &str {
    base.strip_suffix("/api/v1").unwrap()
}

#[tokio::test]
async fn status_prints_health() {
    let (base, _service, _dir) = serve().await;
    let pinv = Pinv::new(root(&base));
    let version = env!("CARGO_PKG_VERSION");

    let text = pinv.run(&["status"]).await;
    let json = pinv.run(&["status", "--json"]).await;

    assert_eq!((text.code, text.stderr.as_str()), (Some(0), ""));
    assert_eq!(text.stdout, format!("ok (v{version})\n"));
    assert_eq!(json.code, Some(0));
    let health: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(
        health,
        serde_json::json!({"status": "ok", "version": version})
    );
}

#[tokio::test]
async fn status_prints_the_health_of_an_unhealthy_server_and_fails() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let report = (
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        axum::Json(serde_json::json!({"status": "unavailable", "version": "1.2.3"})),
    );
    let router = axum::Router::new().fallback(move || async move { report });
    tokio::spawn(async move { axum::serve(listener, router).await });

    let run = Pinv::new(&url).run(&["status"]).await;

    assert_eq!((run.code, run.stderr.as_str()), (Some(1), ""));
    assert_eq!(run.stdout, "unavailable (v1.2.3)\n");
}

#[tokio::test]
async fn a_closed_pipe_is_not_an_error() {
    let (base, _service, _dir) = serve().await;
    let pinv = Pinv::new(root(&base));
    let mut command = pinv.command(&["status"]);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = command.spawn().unwrap();
    // The server shares this runtime, so nothing is answered before the pipe is closed.
    drop(child.stdout.take());
    let output = child.wait_with_output().await.unwrap();

    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert_eq!(output.status.code(), Some(0));
}

#[tokio::test]
async fn errors_are_json_when_asked() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // Hangs up on every connection.
    tokio::spawn(async move { while listener.accept().await.is_ok() {} });

    let run = Pinv::new(&url).run(&["--json", "status"]).await;

    assert_eq!(run.code, Some(4));
    assert_eq!(run.stdout, "");
    let error: serde_json::Value = serde_json::from_str(&run.stderr).unwrap();
    assert_eq!(error["code"], "network");
    assert!(error["detail"].is_string());
    assert!(error.get("status").is_none());
}

#[tokio::test]
async fn the_config_file_supplies_the_url_and_token_file() {
    let (base, _service, _dir) = serve().await;
    let pinv = Pinv::new("");
    let folder = pinv.config_home().join("pinv");
    fs::create_dir(&folder).unwrap();
    let settings = format!("url = '{}'\ntoken_file = 'key'\n", root(&base));
    fs::write(folder.join("config.toml"), settings).unwrap();
    let mut command = pinv.command(&["status"]);
    command.env_remove("PINV_TOKEN");

    let without_key = command.output().await.unwrap();
    fs::write(folder.join("key"), common::TEST_KEY).unwrap();
    let with_key = command.output().await.unwrap();

    assert_eq!(without_key.status.code(), Some(2));
    assert_eq!(with_key.status.code(), Some(0));
}

#[tokio::test]
async fn a_connection_failure_says_why() {
    // A port that was free a moment ago, so nothing listens on it.
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let refused = std::net::TcpStream::connect(closed)
        .unwrap_err()
        .to_string();
    let (base, _service, _dir) = serve().await;
    let without_tls = root(&base).replace("http://", "https://");

    for (url, cause) in [
        (format!("http://{closed}"), refused.as_str()),
        ("http://inventory.invalid".to_owned(), "dns error: "),
        (without_tls, "corrupt message"),
    ] {
        let mut text = Pinv::new(&url).command(&["status"]);
        let mut json = Pinv::new(&url).command(&["status", "--json"]);
        for command in [&mut text, &mut json] {
            // A proxy would answer for the name that does not resolve.
            command.env("NO_PROXY", "*");
        }
        let text = text.output().await.unwrap();
        let json = json.output().await.unwrap();
        let said = String::from_utf8(text.stderr).unwrap();
        let error: serde_json::Value = serde_json::from_slice(&json.stderr).unwrap();

        assert_eq!((text.status.code(), json.status.code()), (Some(4), Some(4)));
        assert!(said.contains(cause), "{url}: {said}");
        assert!(!said.contains(common::TEST_KEY), "{said}");
        assert_eq!(said.matches("/api/v1/health").count(), 1, "{said}");
        assert_eq!(error["code"], "network");
        assert!(error["detail"].as_str().unwrap().contains(cause), "{error}");
    }
}

#[tokio::test]
async fn a_run_that_is_not_at_a_terminal_does_not_look_for_a_newer_version() {
    let (base, _service, _dir) = serve().await;
    let pinv = Pinv::new(root(&base));
    let cache = pinv.config_home().join("cache");
    let mut command = pinv.command(&["status"]);
    command
        .env("XDG_CACHE_HOME", &cache)
        .env_remove("CI")
        .env_remove("PINV_NO_UPDATE_CHECK");

    let output = command.output().await.unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert!(!cache.exists());
}
