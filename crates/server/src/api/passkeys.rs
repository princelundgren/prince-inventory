//! Passkeys, which only the admin's session manages.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::{Extension, Json};
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{NewPasskey, Passkey, PasskeyId, PasskeyOptions, PasskeyRequest};

use super::auth::session_cookie;
use super::extract::{PathParam, SecretBody};
use super::gate::session_of;
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;
use crate::sign_in::SignIn;

/// The `Origin` of the page that asks, which says where the browser is.
pub(super) fn origin_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::ORIGIN)?.to_str().ok()
}

/// List passkeys by name
#[utoipa::path(
    get,
    path = "/auth/passkeys",
    responses((status = 200, description = "Every passkey", body = Vec<Passkey>), Problems)
)]
pub(super) async fn list_passkeys(
    State(service): State<Service>,
) -> Result<Json<Vec<Passkey>>, ApiError> {
    Ok(Json(service.passkeys().await?))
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
    jar: CookieJar,
    SecretBody(request): SecretBody<NewPasskey>,
) -> Result<Created<Passkey>, ApiError> {
    let added = sign_in.add_passkey(session_of(&jar)?, request).await?;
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
