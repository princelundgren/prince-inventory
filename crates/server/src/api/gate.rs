//! The session a request carries.

use axum::http::HeaderMap;
use axum_extra::extract::cookie::CookieJar;

use super::problem::ApiError;
use crate::service::Service;

pub(super) const SESSION_COOKIE: &str = "pinv_session";

/// Whether the request carries the cookie of a valid session.
pub(super) async fn has_session(service: &Service, headers: &HeaderMap) -> Result<bool, ApiError> {
    let cookies = CookieJar::from_headers(headers);
    let Some(cookie) = cookies.get(SESSION_COOKIE) else {
        return Ok(false);
    };
    Ok(service.session_is_valid(cookie.value()).await?)
}
