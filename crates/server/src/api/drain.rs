//! Reads on past an answer sent before the end of a request. Closing with bytes unread resets the
//! connection, and the client gets the reset in place of the answer.

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::Request;
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;
use http_body::{Frame, SizeHint};
use http_body_util::BodyExt;

const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Whatever an unsafe request leaves unread is read and dropped after the answer, for at most
/// [`DRAIN_TIMEOUT`].
pub(crate) async fn unread_bodies(request: Request, next: Next) -> Response {
    if request.method().is_safe() {
        return next.run(request).await;
    }
    let expected = request.headers().get(header::EXPECT);
    let waits_for_leave =
        expected.is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"100-continue"));
    let request = request.map(|body| {
        Body::new(DrainedOnDrop {
            body,
            waits_for_leave,
        })
    });
    next.run(request).await
}

struct DrainedOnDrop {
    body: Body,
    /// The client sends nothing until told to, which the first read does.
    waits_for_leave: bool,
}

impl HttpBody for DrainedOnDrop {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        self.waits_for_leave = false;
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

impl Drop for DrainedOnDrop {
    fn drop(&mut self) {
        if self.waits_for_leave || self.body.is_end_stream() {
            return;
        }
        let mut rest = std::mem::take(&mut self.body);
        tokio::spawn(tokio::time::timeout(DRAIN_TIMEOUT, async move {
            while let Some(Ok(_)) = rest.frame().await {}
        }));
    }
}
