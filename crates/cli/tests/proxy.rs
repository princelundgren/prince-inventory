mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::process::Output;
use std::time::Duration;

use cli::Pinv;
use common::{TEST_KEY, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio::time::timeout;

/// Refuses the one request it takes, and returns that request's head.
async fn proxy() -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let request = tokio::spawn(async move {
        let (mut connection, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(connection.read_u8().await.unwrap());
        }
        let refusal = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        connection.write_all(refusal).await.unwrap();
        String::from_utf8(head).unwrap()
    });
    (url, request)
}

/// The head of the request the proxy got from a `pinv` that has already exited.
async fn head_of(request: JoinHandle<String>) -> String {
    let head = timeout(Duration::from_secs(5), request).await;
    head.expect("the proxy got no request").unwrap()
}

async fn list_tags(server: &str, proxy: &str) -> Output {
    let mut command = Pinv::new(server).command(&["tag", "list"]);
    for name in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        command.env(name, proxy).env(name.to_lowercase(), proxy);
    }
    command.env_remove("NO_PROXY").env_remove("no_proxy");
    command.output().await.unwrap()
}

#[tokio::test]
async fn a_loopback_server_is_reached_without_the_proxy() {
    let (base, _service, _dir) = serve().await;
    let by_address = base.strip_suffix("/api/v1").unwrap();
    let by_name = by_address.replace("127.0.0.1", "localhost");
    let (proxy, request) = proxy().await;

    for server in [by_address, &by_name] {
        let output = list_tags(server, &proxy).await;

        assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{server}");
        assert_eq!(output.status.code(), Some(0), "{server}");
    }
    assert!(!request.is_finished());
}

#[tokio::test]
async fn another_http_server_is_reached_through_the_proxy() {
    let (proxy, request) = proxy().await;

    list_tags("http://inventory.test", &proxy).await;

    let head = head_of(request).await;
    assert!(
        head.starts_with("GET http://inventory.test/api/v1/tags?"),
        "{head}"
    );
}

#[tokio::test]
async fn a_proxy_does_not_see_the_token_of_an_https_server() {
    let (proxy, request) = proxy().await;

    list_tags("https://inventory.test", &proxy).await;

    let head = head_of(request).await;
    assert!(head.starts_with("CONNECT inventory.test:443 "), "{head}");
    assert!(!head.contains(TEST_KEY), "{head}");
}
