//! First-run setup, joining, signing in and out, and what you change about yourself.

use axum::Extension;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use cookie::time::Duration;
use prince_inventory_core::{
    FilterButtons, JoinName, JoinRequest, JoinToken, LoginRequest, PasswordChange, Person,
    PersonName, SessionState, SetupRequest, SignInState,
};

use super::extract::{JsonBody, SecretBody};
use super::gate::{SESSION_COOKIE, session_of, signed_in_person};
use super::problem::{ApiError, Problems};
use crate::service::Service;
use crate::sign_in::SignIn;

/// The longest a session lasts. One that replaces another ends earlier, on the server.
const SESSION_DAYS: i64 = 30;
/// The cookie is for the API, not for the pages of the web app.
const COOKIE_PATH: &str = "/api";

/// Whether the caller is signed in, and as whom, or the server still needs its first person
#[utoipa::path(
    get,
    path = "/auth/session",
    responses((status = 200, description = "Where signing in stands", body = SessionState), Problems)
)]
pub(super) async fn session(
    State(service): State<Service>,
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
) -> Result<axum::Json<SessionState>, ApiError> {
    let (state, person) = if !service.has_password().await? {
        (SignInState::SetupRequired, None)
    } else if let Some(person) = signed_in_person(&service, &headers).await? {
        (SignInState::SignedIn, Some(person))
    } else {
        (SignInState::SignedOut, None)
    };
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    let passkeys = match host {
        Some(host) if state != SignInState::SetupRequired => sign_in.offers_passkeys(host).await?,
        _ => false,
    };
    let public_url = match state {
        SignInState::SignedIn => sign_in.public_url(),
        SignInState::SetupRequired | SignInState::SignedOut => None,
    };
    Ok(axum::Json(SessionState {
        state,
        passkeys,
        name_needed: service.name_needed().await?,
        person,
        public_url,
    }))
}

/// Make the first person with the token the server printed, and sign in
#[utoipa::path(
    post,
    path = "/auth/setup",
    request_body = SetupRequest,
    responses((status = 204, description = "Signed in, with a session cookie"), Problems)
)]
pub(super) async fn set_up(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<SetupRequest>,
) -> Result<(StatusCode, CookieJar), ApiError> {
    let token = sign_in
        .set_up(request.token, request.name, request.password)
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(session_cookie(token, &headers)),
    ))
}

/// Whose join link this is
#[utoipa::path(
    post,
    path = "/auth/join/name",
    request_body = JoinToken,
    responses((status = 200, description = "The name of the person the link is for", body = JoinName),
        Problems)
)]
pub(super) async fn join_name(
    Extension(sign_in): Extension<SignIn>,
    SecretBody(request): SecretBody<JoinToken>,
) -> Result<axum::Json<JoinName>, ApiError> {
    let name = sign_in.join_name(&request.token).await?;
    Ok(axum::Json(JoinName { name }))
}

/// Choose a password with a join link, and sign in
#[utoipa::path(
    post,
    path = "/auth/join",
    request_body = JoinRequest,
    responses((status = 204, description = "Joined and signed in, with a session cookie"), Problems)
)]
pub(super) async fn join(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<JoinRequest>,
) -> Result<(StatusCode, CookieJar), ApiError> {
    let old_session = jar
        .get(SESSION_COOKIE)
        .map(|cookie| cookie.value().to_owned());
    let token = sign_in
        .join(request.token, request.password, old_session)
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(session_cookie(token, &headers)),
    ))
}

/// Sign in with the password, the name where one is needed and, while codes are on, a code
#[utoipa::path(
    post,
    path = "/auth/login",
    request_body = LoginRequest,
    responses((status = 204, description = "Signed in, with a session cookie"), Problems)
)]
pub(super) async fn log_in(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<LoginRequest>,
) -> Result<(StatusCode, CookieJar), ApiError> {
    let token = sign_in
        .log_in(request.name, request.password, request.code)
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(session_cookie(token, &headers)),
    ))
}

/// Sign out: end the session and clear its cookie
#[utoipa::path(
    post,
    path = "/auth/logout",
    responses((status = 204, description = "Signed out"), Problems)
)]
pub(super) async fn log_out(
    State(service): State<Service>,
    jar: CookieJar,
) -> Result<(StatusCode, CookieJar), ApiError> {
    if let Some(cookie) = jar.get(SESSION_COOKIE) {
        service.end_session(cookie.value()).await?;
    }
    let jar = jar.remove(Cookie::build(SESSION_COOKIE).path(COOKIE_PATH));
    Ok((StatusCode::NO_CONTENT, jar))
}

/// Change your password, which ends your other sessions
#[utoipa::path(
    post,
    path = "/auth/password",
    request_body = PasswordChange,
    responses((status = 204, description = "The password is changed, every earlier session has \
        ended and this browser has a new session cookie"), Problems)
)]
pub(super) async fn change_password(
    Extension(sign_in): Extension<SignIn>,
    headers: HeaderMap,
    jar: CookieJar,
    SecretBody(request): SecretBody<PasswordChange>,
) -> Result<(StatusCode, CookieJar), ApiError> {
    let token = sign_in.change_password(session_of(&jar)?, request).await?;
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(session_cookie(token, &headers)),
    ))
}

/// Change your name
#[utoipa::path(
    patch,
    path = "/auth/me",
    request_body = PersonName,
    responses((status = 200, description = "The renamed person", body = Person), Problems)
)]
pub(super) async fn rename_me(
    State(service): State<Service>,
    jar: CookieJar,
    JsonBody(request): JsonBody<PersonName>,
) -> Result<axum::Json<Person>, ApiError> {
    let person = service.rename(&session_of(&jar)?, &request.name).await?;
    Ok(axum::Json(person))
}

/// The item-list filters you chose as buttons
#[utoipa::path(
    get,
    path = "/auth/me/filter-buttons",
    responses((status = 200, description = "Your choice, null if you made none",
        body = FilterButtons), Problems)
)]
pub(super) async fn filter_buttons(
    State(service): State<Service>,
    jar: CookieJar,
) -> Result<axum::Json<FilterButtons>, ApiError> {
    let buttons = service.filter_buttons(&session_of(&jar)?).await?;
    Ok(axum::Json(buttons))
}

/// Choose which item-list filters are buttons
#[utoipa::path(
    put,
    path = "/auth/me/filter-buttons",
    request_body = FilterButtons,
    responses((status = 200, description = "Your choice as stored", body = FilterButtons),
        Problems)
)]
pub(super) async fn set_filter_buttons(
    State(service): State<Service>,
    jar: CookieJar,
    JsonBody(request): JsonBody<FilterButtons>,
) -> Result<axum::Json<FilterButtons>, ApiError> {
    let buttons = service
        .set_filter_buttons(&session_of(&jar)?, request)
        .await?;
    Ok(axum::Json(buttons))
}

/// `Secure` only for a page served over HTTPS, since a browser drops it otherwise. The
/// cross-site check has already matched the `Origin` to this server.
pub(super) fn session_cookie(token: String, headers: &HeaderMap) -> Cookie<'static> {
    let origin = headers.get(header::ORIGIN);
    let over_https = origin.is_some_and(|origin| {
        origin
            .as_bytes()
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"https://"))
    });
    Cookie::build((SESSION_COOKIE, token))
        .path(COOKIE_PATH)
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(over_https)
        .max_age(Duration::days(SESSION_DAYS))
        .build()
}
