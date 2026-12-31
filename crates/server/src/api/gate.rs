//! Who may call each operation. A route is closed by being added through [`at`].

use axum::Extension;
use axum::extract::Request;
use axum::http::{HeaderMap, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{Person, PersonId, Scope};
use utoipa::Modify;
use utoipa::openapi::OpenApi as Document;
use utoipa::openapi::security::{
    ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityRequirement, SecurityScheme,
};
use utoipa_axum::router::OpenApiRouter;

use super::problem::ApiError;
use crate::service::{Credential, Service};

pub(super) const SESSION_COOKIE: &str = "pinv_session";
const SESSION_SCHEME: &str = "session";
const KEY_SCHEME: &str = "api_key";

/// The level of an operation. The admin's session opens every level but [`Access::AnyKey`].
#[derive(Debug, Clone, Copy)]
pub(super) enum Access {
    Read,
    Write,
    Manage,
    /// No API key opens it.
    Admin,
    /// Every API key opens it, and the session does not.
    AnyKey,
}

impl Access {
    /// The lowest scope a key needs, if a key can have it at all.
    fn key_scope(self) -> Option<Scope> {
        match self {
            Self::Read | Self::AnyKey => Some(Scope::Read),
            Self::Write => Some(Scope::Write),
            Self::Manage => Some(Scope::Manage),
            Self::Admin => None,
        }
    }

    fn takes_session(self) -> bool {
        !matches!(self, Self::AnyKey)
    }
}

enum Caller {
    Session,
    Key(Scope),
}

/// Closes `routes` to callers below `access`, and says so in their documentation. The router
/// needs the [`Service`] as an extension.
pub(super) fn at(access: Access, mut routes: OpenApiRouter<Service>) -> OpenApiRouter<Service> {
    for path in routes.get_openapi_mut().paths.paths.values_mut() {
        let operations = [
            &mut path.get,
            &mut path.put,
            &mut path.post,
            &mut path.delete,
            &mut path.patch,
        ];
        for operation in operations.into_iter().flatten() {
            operation.security = Some(requirements(access));
        }
    }
    routes.route_layer(middleware::from_fn(
        move |Extension(service): Extension<Service>, request: Request, next: Next| {
            admit(access, service, request, next)
        },
    ))
}

async fn admit(access: Access, service: Service, request: Request, next: Next) -> Response {
    match caller(&service, request.headers()).await {
        Ok(Some(Caller::Session)) if access.takes_session() => next.run(request).await,
        Ok(Some(Caller::Key(scope))) if access.key_scope().is_some_and(|need| scope >= need) => {
            next.run(request).await
        }
        Ok(Some(Caller::Key(_))) => ApiError::insufficient_scope().into_response(),
        Ok(Some(Caller::Session) | None) => ApiError::unauthenticated().into_response(),
        Err(error) => error.into_response(),
    }
}

/// axum runs this outside every `route_layer`, so it asks for a caller itself.
pub(super) async fn method_not_allowed(
    Extension(service): Extension<Service>,
    headers: HeaderMap,
) -> ApiError {
    match require_caller(&service, &headers).await {
        Ok(()) => ApiError::method_not_allowed(),
        Err(error) => error,
    }
}

/// Refuses a request that has no caller. A write asks again once its body has arrived, since the
/// session or key it was let in with may have ended while the client held the body back.
pub(super) async fn require_caller(service: &Service, headers: &HeaderMap) -> Result<(), ApiError> {
    let caller = caller(service, headers).await?;
    caller.map(drop).ok_or_else(ApiError::unauthenticated)
}

async fn caller(service: &Service, headers: &HeaderMap) -> Result<Option<Caller>, ApiError> {
    Ok(match credential(headers) {
        Some(Credential::ApiKey(token)) => {
            let scope = service.scope_of_api_key(&token).await?;
            scope.map(Caller::Key)
        }
        Some(Credential::Session(token)) => {
            let is_valid = service.session_is_valid(&token).await?;
            is_valid.then_some(Caller::Session)
        }
        None => None,
    })
}

/// The scope of the API key the request has now; a session is no key.
pub(super) async fn key_scope(service: &Service, headers: &HeaderMap) -> Result<Scope, ApiError> {
    match caller(service, headers).await? {
        Some(Caller::Key(scope)) => Ok(scope),
        Some(Caller::Session) | None => Err(ApiError::unauthenticated()),
    }
}

/// What the request is to be let in with. A bearer token is judged alone: a cookie beside a wrong
/// one does not help.
pub(super) fn credential(headers: &HeaderMap) -> Option<Credential> {
    if let Some(token) = bearer_token(headers) {
        return Some(Credential::ApiKey(token.to_owned()));
    }
    session_token(headers).map(Credential::Session)
}

fn session_token(headers: &HeaderMap) -> Option<String> {
    let cookies = CookieJar::from_headers(headers);
    let cookie = cookies.get(SESSION_COOKIE)?;
    Some(cookie.value().to_owned())
}

/// The token of the session cookie, for a handler behind [`Access::Admin`] that acts for it.
pub(super) fn session_of(jar: &CookieJar) -> Result<String, ApiError> {
    let cookie = jar.get(SESSION_COOKIE);
    let cookie = cookie.ok_or_else(ApiError::unauthenticated)?;
    Ok(cookie.value().to_owned())
}

/// Whose session the cookie carries, for a handler behind [`Access::Admin`] that reads what is
/// theirs.
pub(super) async fn person_of(service: &Service, jar: &CookieJar) -> Result<PersonId, ApiError> {
    let person = service.session_person(&session_of(jar)?).await?;
    let person = person.ok_or_else(ApiError::unauthenticated)?;
    Ok(person.id)
}

/// Whose valid session the request carries the cookie of.
pub(super) async fn signed_in_person(
    service: &Service,
    headers: &HeaderMap,
) -> Result<Option<Person>, ApiError> {
    let Some(token) = session_token(headers) else {
        return Ok(None);
    };
    Ok(service.session_person(&token).await?)
}

/// The token of the first `Bearer` authorization; empty, so never valid, if it cannot be read.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let values = headers.get_all(header::AUTHORIZATION);
    values.iter().find_map(|value| {
        let mut parts = value.as_bytes().splitn(2, u8::is_ascii_whitespace);
        let scheme = parts.next()?;
        let token = parts.next().unwrap_or_default().trim_ascii();
        scheme
            .eq_ignore_ascii_case(b"bearer")
            .then(|| std::str::from_utf8(token).unwrap_or_default())
    })
}

/// Any one of these opens the operation.
fn requirements(access: Access) -> Vec<SecurityRequirement> {
    let session = access
        .takes_session()
        .then(|| SecurityRequirement::new(SESSION_SCHEME, [""; 0]));
    let key = access
        .key_scope()
        .map(|scope| SecurityRequirement::new(KEY_SCHEME, [scope.as_str()]));
    session.into_iter().chain(key).collect()
}

/// Declares the two ways of signing in that the operations refer to.
pub(super) struct SecuritySchemes;

impl Modify for SecuritySchemes {
    fn modify(&self, document: &mut Document) {
        let components = document.components.get_or_insert_default();
        let cookie = ApiKey::Cookie(ApiKeyValue::new(SESSION_COOKIE));
        components.add_security_scheme(SESSION_SCHEME, SecurityScheme::ApiKey(cookie));
        let bearer = HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build();
        components.add_security_scheme(KEY_SCHEME, SecurityScheme::Http(bearer));
    }
}
