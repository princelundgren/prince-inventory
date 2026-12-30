//! The host names the server answers to, and the headers on its answers.

mod common;

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use common::{TEST_KEY, serve_with};
use prince_inventory_core::{Attachment, ItemDraft};
use prince_inventory_server::ServerOptions;
use prince_inventory_server::service::Service;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const PUBLIC_URL: &str = "https://inventory.example.com";
const POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; object-src 'none'; \
                      base-uri 'none'; frame-ancestors 'none'; \
                      form-action 'self'; img-src 'self' blob:";

/// A server known by [`PUBLIC_URL`], and its address.
async fn serve() -> (String, Service, TempDir) {
    let (base, service, dir) = serve_with(ServerOptions {
        public_urls: vec![PUBLIC_URL.parse().unwrap()],
        ..ServerOptions::default()
    })
    .await;
    let address = base.trim_start_matches("http://");
    let address = address.trim_end_matches("/api/v1").to_owned();
    (address, service, dir)
}

/// What the server answers to a request written out in full, which must close the connection.
async fn exchange(address: &str, request: &str) -> String {
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    connection.read_to_end(&mut answer).await.unwrap();
    String::from_utf8(answer).unwrap()
}

/// A request line and `headers`, without a `Host` of its own.
fn request(method: &str, path: &str, headers: &str) -> String {
    format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n{headers}\r\n")
}

async fn health_for(address: &str, host: &str) -> String {
    let headers = format!("Host: {host}\r\n");
    exchange(address, &request("GET", "/api/v1/health", &headers)).await
}

fn status(answer: &str) -> &str {
    answer.split(' ').nth(1).unwrap()
}

/// The values of the header `name`, which is written in lower case.
fn header<'a>(answer: &'a str, name: &str) -> Vec<&'a str> {
    let head = answer.split("\r\n\r\n").next().unwrap();
    head.lines()
        .filter_map(|line| line.split_once(": "))
        .filter(|(found, _)| *found == name)
        .map(|(_, value)| value)
        .collect()
}

fn assert_unknown_host(answer: &str) {
    assert_eq!(status(answer), "403", "{answer}");
    assert!(answer.contains(r#""code":"unknown_host""#), "{answer}");
}

#[tokio::test]
async fn localhost_addresses_and_public_hosts_are_answered() {
    let (address, _service, _dir) = serve().await;

    for host in [
        "localhost",
        "LOCALHOST:8080",
        "127.0.0.1:9",
        "192.168.1.5",
        "[::1]:8080",
        "[::1]",
        "inventory.example.com",
        "Inventory.Example.COM:8443",
    ] {
        let answer = health_for(&address, host).await;
        assert_eq!(status(&answer), "200", "{host}: {answer}");
    }
}

#[tokio::test]
async fn other_host_names_are_refused() {
    let (address, _service, _dir) = serve().await;

    for host in [
        "evil.example",
        "localhost.evil.example",
        "127.0.0.1.evil.example",
        "inventory.example.com.evil.example",
        "evil.example@localhost",
        "",
    ] {
        assert_unknown_host(&health_for(&address, host).await);
    }
    let none = "GET /api/v1/health HTTP/1.0\r\n\r\n";
    assert_unknown_host(&exchange(&address, none).await);
    let two = "Host: localhost\r\nHost: evil.example\r\n";
    let two = request("GET", "/api/v1/health", two);
    assert_unknown_host(&exchange(&address, &two).await);
    let outside_the_api = request("GET", "/", "Host: evil.example\r\n");
    assert_unknown_host(&exchange(&address, &outside_the_api).await);
}

#[tokio::test]
async fn a_refused_request_changes_nothing() {
    let (address, service, _dir) = serve().await;
    let body = r#"{"name":"wood"}"#;
    let headers = format!(
        "Host: evil.example\r\nAuthorization: Bearer {TEST_KEY}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );

    let post = request("POST", "/api/v1/tags", &headers) + body;

    assert_unknown_host(&exchange(&address, &post).await);
    assert_eq!(
        service.list_tags(Default::default()).await.unwrap().total,
        0
    );
}

#[tokio::test]
async fn api_answers_are_not_stored_or_reinterpreted() {
    let (address, service, _dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let url = format!("http://{address}/api/v1/items/{}/attachments", item.id.0);
    let upload = common::http().post(format!("{url}?filename=a.txt"));
    let upload = upload.body("abc").send().await.unwrap();
    let attachment: Attachment = upload.json().await.unwrap();
    let key = format!("Host: localhost\r\nAuthorization: Bearer {TEST_KEY}\r\n");
    let download = format!("/api/v1/attachments/{}/content", attachment.id.0);

    for (method, path, headers, expected) in [
        ("GET", "/api/v1/items", key.as_str(), "200"),
        ("GET", download.as_str(), key.as_str(), "200"),
        ("GET", "/api/v1/items", "Host: localhost\r\n", "401"),
        ("GET", "/api/v1/nothing", key.as_str(), "404"),
        ("DELETE", "/api/v1/health", key.as_str(), "405"),
        ("GET", "/api/v1/items", "Host: evil.example\r\n", "403"),
    ] {
        let answer = exchange(&address, &request(method, path, headers)).await;

        assert_eq!(status(&answer), expected, "{path}: {answer}");
        assert_eq!(header(&answer, "cache-control"), ["no-store"], "{answer}");
        let sniffing = header(&answer, "x-content-type-options");
        assert_eq!(sniffing, ["nosniff"], "{answer}");
        let policy = header(&answer, "content-security-policy");
        assert_eq!(policy, [POLICY], "{answer}");
    }
}

#[cfg(feature = "embed-web")]
#[tokio::test]
async fn the_web_page_has_the_security_headers() {
    let (address, _service, _dir) = serve().await;

    let answer = exchange(&address, &request("GET", "/", "Host: localhost\r\n")).await;

    assert_eq!(status(&answer), "200");
    assert_eq!(header(&answer, "x-content-type-options"), ["nosniff"]);
    assert_eq!(header(&answer, "content-security-policy"), [POLICY]);
}

/// Killed when dropped.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn server(dir: &TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_prince-inventory"));
    command
        .current_dir(dir.path())
        .args(["--bind", "127.0.0.1:0"])
        .env_clear()
        .env("RUST_LOG", "off")
        .stderr(Stdio::piped());
    command
}

#[tokio::test]
async fn public_urls_come_from_the_variable_as_a_list_and_from_the_option() {
    for from_option in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut command = server(&dir);
        if from_option {
            command.args(["--public-url", "http://one.example"]);
            command.args(["--public-url", "https://two.example:8443"]);
        } else {
            let list = "http://one.example,https://two.example:8443";
            command.env("PRINCE_INVENTORY_PUBLIC_URL", list);
        }
        let mut running = Running(command.spawn().unwrap());
        // With no password, the first line names the address.
        let mut line = String::new();
        BufReader::new(running.0.stderr.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address = line.split('/').nth(2).unwrap();

        for host in ["one.example", "two.example"] {
            let answer = health_for(address, host).await;
            assert_eq!(status(&answer), "200", "{host}: {answer}");
        }
        assert_unknown_host(&health_for(address, "three.example").await);
    }
}

#[test]
fn a_public_url_without_a_web_scheme_and_host_stops_the_server() {
    for url in ["ftp://x", "inventory.example.com", "https://", ""] {
        let dir = tempfile::tempdir().unwrap();

        let output = server(&dir).args(["--public-url", url]).output().unwrap();

        assert_eq!(output.status.code(), Some(2), "{url}");
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(said.contains("--public-url"), "{said}");
    }
}
