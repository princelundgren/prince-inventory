//! Serves HTTP over connections that are limited in number and in how long each can stall.

use std::pin::pin;
use std::time::Duration;

use axum::Router;
use axum::serve::Listener;
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_io_timeout::TimeoutWriter;

/// What [`serve`] allows its clients.
#[derive(Debug, Clone)]
pub struct ConnectionLimits {
    /// How many connections can be open; the next ones wait to be accepted.
    pub max_connections: usize,
    /// How long a client can take to send the head of a request, or to start another.
    pub header_timeout: Duration,
    /// How long a write to a client can wait for room in the send buffer of the socket.
    pub stalled_write_timeout: Duration,
    /// How long requests can go on once the server is told to stop.
    pub shutdown_timeout: Duration,
}

impl Default for ConnectionLimits {
    fn default() -> Self {
        Self {
            // With a file open for each, still below 1024 descriptors, the usual limit on Linux.
            max_connections: 256,
            header_timeout: Duration::from_secs(30),
            // There is room only once a good part of the buffer is free, which takes a slow client long.
            stalled_write_timeout: Duration::from_secs(2 * 60),
            // Below the 10 seconds container runtimes wait before they kill.
            shutdown_timeout: Duration::from_secs(5),
        }
    }
}

/// Serves `router` until `shutdown` completes, then lets the open requests finish within
/// [`ConnectionLimits::shutdown_timeout`] and closes what is left.
pub async fn serve(
    mut listener: TcpListener,
    router: Router,
    limits: ConnectionLimits,
    shutdown: impl Future<Output = ()>,
) {
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(limits.header_timeout);
    let service = TowerToHyperService::new(router);
    let graceful = GracefulShutdown::new();
    let mut connections = JoinSet::new();
    let mut shutdown = pin!(shutdown);

    loop {
        let has_room = connections.len() < limits.max_connections;
        let stream = tokio::select! {
            // axum's `accept` handles the errors, and waits when out of file descriptors.
            (stream, _) = Listener::accept(&mut listener), if has_room => stream,
            Some(_) = connections.join_next() => continue,
            () = &mut shutdown => break,
        };
        let mut stream = TimeoutWriter::new(stream);
        stream.set_timeout(Some(limits.stalled_write_timeout));
        let connection = http.serve_connection(TokioIo::new(Box::pin(stream)), service.clone());
        let connection = graceful.watch(connection);
        connections.spawn(async move {
            if let Err(error) = connection.await {
                tracing::debug!(%error, "connection ended early");
            }
        });
    }

    drop(listener);
    if timeout(limits.shutdown_timeout, graceful.shutdown())
        .await
        .is_err()
    {
        tracing::warn!("closing connections that did not finish in time");
        connections.shutdown().await;
    }
}
