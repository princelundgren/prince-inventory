//! Passkeys: signing in with one, which anyone may try, and managing them, which only a session
//! may, each person its own.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::{Extension, Json};
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{
    NewPasskey, Passkey, PasskeyId, PasskeyOptions, PasskeyRequest, PasskeySignIn,
    PasskeySignInOptions,
};

use super::auth::session_cookie;
use super::extract::{PathParam, SecretBody};
use super::gate::{person_of, session_of};
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;
use crate::sign_in::SignIn;

/// The `Origin` of the page that asks, which says where the browser is. The cross-site check has
/// refused a request with more than one.
fn origin_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::ORIGIN)?.to_str().ok()
}

/// Start signing in with a passkey at the address the page is on
#[utoipa::path(
    post,
    path = "/auth/login/passkey/start",
    responses((status = 200, description = "What the browser signs, which waits 5 minutes",
        body = PasskeySignInOptions), Problems)
)]
pub(super) async fn start_sign_in(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
) -> Result<Json<PasskeySignInOptions>, ApiError> {
    Ok(Json(
        sign_in.start_passkey_sign_in(origin_of(&headers)).await?,
    ))
}

/// Sign in with a passkey
#[utoipa::path(
    post,
    path = "/auth/login/passkey",
    request_body = PasskeySignIn,
    responses((status = 204, description = "Signed in, with a session cookie"), Problems)
)]
pub(super) async fn finish_sign_in(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<PasskeySignIn>,
) -> Result<(StatusCode, CookieJar), ApiError> {
    let token = sign_in
        .log_in_with_passkey(origin_of(&headers), request)
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(session_cookie(token, &headers)),
    ))
}

/// List passkeys by name
#[utoipa::path(
    get,
    path = "/auth/passkeys",
    responses((status = 200, description = "Every passkey", body = Vec<Passkey>), Problems)
)]
pub(super) async fn list_passkeys(
    State(service): State<Service>,
    jar: CookieJar,
) -> Result<Json<Vec<Passkey>>, ApiError> {
    let person = person_of(&service, &jar).await?;
    Ok(Json(service.passkeys(person).await?))
}

/// Start adding a passkey at the address the page is on
#[utoipa::path(
    post,
    path = "/auth/passkeys/start",
    request_body = PasskeyRequest,
    responses((status = 200, description = "What the browser makes the passkey from, which waits \
        5 minutes", body = PasskeyOptions), Problems)
)]
pub(super) async fn start_passkey(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<PasskeyRequest>,
) -> Result<Json<PasskeyOptions>, ApiError> {
    let session = session_of(&jar)?;
    let options = sign_in.start_passkey(session, origin_of(&headers), request);
    Ok(Json(options.await?))
}

/// Add the passkey the browser made
#[utoipa::path(
    post,
    path = "/auth/passkeys",
    request_body = NewPasskey,
    responses(
        (status = 201, description = "The passkey", body = Passkey,
            headers(("Location" = String, description = "The path that removes the passkey"))),
        Problems
    )
)]
pub(super) async fn add_passkey(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<NewPasskey>,
) -> Result<Created<Passkey>, ApiError> {
    let added = sign_in
        .add_passkey(session_of(&jar)?, origin_of(&headers), request)
        .await?;
    let path = format!("/api/v1/auth/passkeys/{}", added.id.0);
    Ok(created(path, added))
}

/// Remove a passkey
#[utoipa::path(
    delete,
    path = "/auth/passkeys/{id}",
    params(("id" = i64, Path, description = "The passkey")),
    responses((status = 204, description = "The passkey no longer works, every earlier session \
        has ended and this browser has a new session cookie"), Problems)
)]
pub(super) async fn remove_passkey(
    State(service): State<Service>,
    headers: HeaderMap,
    jar: CookieJar,
    PathParam(id): PathParam<i64>,
) -> Result<(StatusCode, CookieJar), ApiError> {
    let session = session_of(&jar)?;
    let removed = service.remove_passkey(&session, PasskeyId(id));
    let token = removed.await?.map_err(|_| ApiError::unauthenticated())?;
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(session_cookie(token, &headers)),
    ))
}
