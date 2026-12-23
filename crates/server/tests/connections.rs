//! What bounds connections in time and number, over real sockets and with short limits.

use std::future::pending;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use prince_inventory_server::{ConnectionLimits, serve};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

/// Far more than the socket buffers of both ends hold.
const LARGE_BODY_BYTES: usize = 64 * 1024 * 1024;
const SHORT: Duration = Duration::from_secs(1);
/// For what should happen soon, on a busy machine too.
const PATIENCE: Duration = Duration::from_secs(20);

/// Limits no test reaches, each to be shortened by the test that is about it.
fn generous() -> ConnectionLimits {
    ConnectionLimits {
        max_connections: 100,
        header_timeout: Duration::from_secs(600),
        stalled_write_timeout: Duration::from_secs(600),
        shutdown_timeout: Duration::from_secs(600),
    }
}

struct Server {
    address: SocketAddr,
    /// Told when a request reaches `/never`.
    never_reached: Arc<Notify>,
    stop: oneshot::Sender<()>,
    running: JoinHandle<()>,
}

async fn start(limits: ConnectionLimits) -> Server {
    let never_reached = Arc::new(Notify::new());
    let reached = Arc::clone(&never_reached);
    let never = async move || {
        reached.notify_one();
        pending::<()>().await
    };
    let router = Router::new()
        .route("/small", get(async || "small"))
        .route("/large", get(async || vec![b'a'; LARGE_BODY_BYTES]))
        .route("/never", get(never));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let running = tokio::spawn(serve(listener, router, limits, async {
        let _ = stopped.await;
    }));
    Server {
        address,
        never_reached,
        stop,
        running,
    }
}

impl Server {
    async fn send(&self, bytes: &str) -> TcpStream {
        let mut connection = TcpStream::connect(self.address).await.unwrap();
        connection.write_all(bytes.as_bytes()).await.unwrap();
        connection
    }

    async fn get(&self, path: &str) -> TcpStream {
        self.send(&format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n"))
            .await
    }
}

/// Reads until the server closes the connection, and returns how many bytes came.
async fn read_to_close(connection: &mut TcpStream) -> usize {
    let mut received = Vec::new();
    // A reset is a close too, and leaves what came before it in `received`.
    let _ = timeout(PATIENCE, connection.read_to_end(&mut received))
        .await
        .expect("the server should close the connection");
    received.len()
}

async fn expect_answer(connection: &mut TcpStream) {
    let mut start = [0; 15];
    timeout(PATIENCE, connection.read_exact(&mut start))
        .await
        .expect("the server should answer")
        .unwrap();
    assert_eq!(&start, b"HTTP/1.1 200 OK");
}

#[tokio::test]
async fn a_connection_that_does_not_finish_its_headers_is_closed() {
    let server = start(ConnectionLimits {
        header_timeout: SHORT,
        ..generous()
    })
    .await;
    let started = Instant::now();

    let mut silent = server.send("").await;
    let mut halfway = server.send("GET /small HTTP/1.1\r\nHost: loc").await;

    assert_eq!(read_to_close(&mut silent).await, 0);
    assert_eq!(read_to_close(&mut halfway).await, 0);
    assert!(started.elapsed() >= SHORT);
}

#[tokio::test]
async fn a_connection_left_idle_after_a_response_is_closed() {
    let server = start(ConnectionLimits {
        header_timeout: SHORT,
        ..generous()
    })
    .await;
    let started = Instant::now();
    let mut connection = server.get("/small").await;
    expect_answer(&mut connection).await;

    read_to_close(&mut connection).await;

    assert!(started.elapsed() >= SHORT);
}

#[tokio::test]
async fn a_response_whose_client_stops_reading_is_ended() {
    let server = start(ConnectionLimits {
        stalled_write_timeout: SHORT,
        ..generous()
    })
    .await;
    let mut connection = server.get("/large").await;
    expect_answer(&mut connection).await;

    sleep(SHORT * 3).await;

    assert!(read_to_close(&mut connection).await < LARGE_BODY_BYTES);
}

#[tokio::test]
async fn a_response_read_slowly_arrives_whole() {
    let server = start(ConnectionLimits {
        stalled_write_timeout: SHORT,
        ..generous()
    })
    .await;
    let mut connection = server.get("/large").await;
    let started = Instant::now();

    let mut chunk = vec![0; 2 * 1024 * 1024];
    let mut received = 0;
    while received < LARGE_BODY_BYTES {
        sleep(Duration::from_millis(60)).await;
        received += connection.read_exact(&mut chunk).await.unwrap();
    }

    assert!(started.elapsed() > SHORT);
}

#[tokio::test]
async fn a_connection_over_the_limit_waits_for_a_place() {
    let server = start(ConnectionLimits {
        max_connections: 2,
        ..generous()
    })
    .await;
    let mut first = server.get("/small").await;
    let mut second = server.get("/small").await;
    expect_answer(&mut first).await;
    expect_answer(&mut second).await;

    let mut third = server.get("/small").await;
    let early = timeout(Duration::from_millis(300), third.read_u8()).await;
    assert!(early.is_err(), "the third connection should have to wait");

    drop(first);
    expect_answer(&mut third).await;
}

#[tokio::test]
async fn stopping_lets_a_running_response_finish() {
    let server = start(generous()).await;
    let mut connection = server.get("/large").await;
    expect_answer(&mut connection).await;

    server.stop.send(()).unwrap();

    assert!(read_to_close(&mut connection).await > LARGE_BODY_BYTES);
    timeout(PATIENCE, server.running).await.unwrap().unwrap();
    assert!(TcpStream::connect(server.address).await.is_err());
}

#[tokio::test]
async fn stopping_waits_only_so_long_for_clients() {
    let server = start(ConnectionLimits {
        shutdown_timeout: SHORT,
        ..generous()
    })
    .await;
    let mut unread = server.get("/large").await;
    expect_answer(&mut unread).await;
    let mut halfway = server.send("GET /small HTTP/1.1\r\nHost: loc").await;
    let mut unanswered = server.get("/never").await;
    // Connections are accepted in order, so by then `halfway` has been too.
    server.never_reached.notified().await;

    let stopping = Instant::now();
    server.stop.send(()).unwrap();
    timeout(PATIENCE, server.running).await.unwrap().unwrap();

    assert!(stopping.elapsed() >= SHORT);
    assert!(read_to_close(&mut unread).await < LARGE_BODY_BYTES);
    assert_eq!(read_to_close(&mut unanswered).await, 0);
    assert_eq!(read_to_close(&mut halfway).await, 0);
}
