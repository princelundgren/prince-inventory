//! API keys, which only the admin's session manages.

use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{ApiKey, ApiKeyId, ApiKeyRequest, NewApiKey};

use super::extract::{PathParam, SecretBody};
use super::gate::session_of;
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;
use crate::sign_in::SignIn;

/// List API keys by name
#[utoipa::path(
    get,
    path = "/api-keys",
    responses((status = 200, description = "Every key, without its token", body = Vec<ApiKey>),
        Problems)
)]
pub(super) async fn list_api_keys(
    State(service): State<Service>,
) -> Result<Json<Vec<ApiKey>>, ApiError> {
    Ok(Json(service.list_api_keys().await?))
}

/// Create an API key; its token is in this answer only
#[utoipa::path(
    post,
    path = "/api-keys",
    request_body = ApiKeyRequest,
    responses(
        (status = 201, description = "The key and its token", body = NewApiKey,
            headers(("Location" = String, description = "The path that revokes the key"))),
        Problems
    )
)]
pub(super) async fn create_api_key(
    Extension(sign_in): Extension<SignIn>,
    jar: CookieJar,
    SecretBody(request): SecretBody<ApiKeyRequest>,
) -> Result<Created<NewApiKey>, ApiError> {
    let new = sign_in.create_api_key(session_of(&jar)?, request).await?;
    Ok(created(format!("/api/v1/api-keys/{}", new.key.id.0), new))
}

/// Revoke an API key
#[utoipa::path(
    delete,
    path = "/api-keys/{id}",
    params(("id" = i64, Path, description = "The key")),
    responses((status = 204, description = "The key no longer works"), Problems)
)]
pub(super) async fn revoke_api_key(
    State(service): State<Service>,
    jar: CookieJar,
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError> {
    let session = session_of(&jar)?;
    let revoked = service.revoke_api_key_for_session(&session, ApiKeyId(id));
    revoked.await?.map_err(|_| ApiError::unauthenticated())?;
    Ok(StatusCode::NO_CONTENT)
}
