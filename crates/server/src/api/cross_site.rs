//! Refuses the writes a browser makes for another site: a browser sends the session cookie with
//! them, and signing in or setting up needs none.

use axum::extract::Request;
use axum::http::{HeaderMap, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::problem::ApiError;

/// Answers 403 to a request that may change something and comes from another origin.
pub(super) async fn refuse(request: Request, next: Next) -> Response {
    if !request.method().is_safe() && is_cross_site(request.headers()) {
        return ApiError::cross_site().into_response();
    }
    next.run(request).await
}

/// Whether a browser says the request comes from another origin. A client that is not a browser
/// sends neither header.
fn is_cross_site(headers: &HeaderMap) -> bool {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let origin = origins.next();
    if origins.next().is_some() {
        return true;
    }
    let mut sites = headers.get_all("sec-fetch-site").iter();
    if let Some(site) = sites.next() {
        return sites.next().is_some() || (site != "same-origin" && site != "none");
    }
    // Browsers leave `Sec-Fetch-Site` out over plain HTTP to anything but the local machine.
    let Some(origin) = origin else {
        return false;
    };
    let origin_host = origin
        .to_str()
        .ok()
        .and_then(|origin| Some(origin.split_once("://")?.1));
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    !matches!((origin_host, host), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
}
