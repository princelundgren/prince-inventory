//! Codes from an authenticator app, which only a session manages, each person its own.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::{Extension, Json};
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{
    CodeSecret, CodesState, CodesTurnedOn, Confirmation, FirstCode, RecoveryCodes,
};

use super::auth::session_cookie;
use super::extract::SecretBody;
use super::gate::{person_of, session_of};
use super::problem::{ApiError, Problems};
use crate::service::Service;
use crate::sign_in::SignIn;

/// Whether codes are on, and how many recovery codes are left
#[utoipa::path(
    get,
    path = "/auth/codes",
    responses((status = 200, description = "Where codes stand", body = CodesState), Problems)
)]
pub(super) async fn get_codes(
    State(service): State<Service>,
    jar: CookieJar,
) -> Result<Json<CodesState>, ApiError> {
    let person = person_of(&service, &jar).await?;
    Ok(Json(service.codes_state(person).await?))
}

/// Make a new secret for an authenticator app
#[utoipa::path(
    post,
    path = "/auth/codes/start",
    request_body = Confirmation,
    responses((status = 200, description = "The secret, which waits 5 minutes for its first code",
        body = CodeSecret), Problems)
)]
pub(super) async fn start_codes(
    Extension(sign_in): Extension<SignIn>,
    jar: CookieJar,
    SecretBody(request): SecretBody<Confirmation>,
) -> Result<Json<CodeSecret>, ApiError> {
    let secret = sign_in.start_codes(session_of(&jar)?, request).await?;
    Ok(Json(secret))
}

/// Turn codes on with a first code from the new secret
#[utoipa::path(
    post,
    path = "/auth/codes",
    request_body = FirstCode,
    responses((status = 200, description = "Codes are on, every earlier session has ended and \
        this browser has a new session cookie", body = CodesTurnedOn), Problems)
)]
pub(super) async fn turn_codes_on(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<FirstCode>,
) -> Result<(CookieJar, Json<CodesTurnedOn>), ApiError> {
    let session = session_of(&jar)?;
    let (on, token) = sign_in.turn_codes_on(session, request.code).await?;
    Ok((jar.add(session_cookie(token, &headers)), Json(on)))
}

/// Replace the recovery codes
#[utoipa::path(
    post,
    path = "/auth/codes/recovery",
    request_body = Confirmation,
    responses((status = 200, description = "The new recovery codes", body = RecoveryCodes),
        Problems)
)]
pub(super) async fn replace_recovery_codes(
    Extension(sign_in): Extension<SignIn>,
    jar: CookieJar,
    SecretBody(request): SecretBody<Confirmation>,
) -> Result<Json<RecoveryCodes>, ApiError> {
    let session = session_of(&jar)?;
    let codes = sign_in.replace_recovery_codes(session, request).await?;
    Ok(Json(codes))
}

/// Turn codes off
#[utoipa::path(
    post,
    path = "/auth/codes/off",
    request_body = Confirmation,
    responses((status = 204, description = "Codes are off"), Problems)
)]
pub(super) async fn turn_codes_off(
    Extension(sign_in): Extension<SignIn>,
    jar: CookieJar,
    SecretBody(request): SecretBody<Confirmation>,
) -> Result<StatusCode, ApiError> {
    sign_in.turn_codes_off(session_of(&jar)?, request).await?;
    Ok(StatusCode::NO_CONTENT)
}
