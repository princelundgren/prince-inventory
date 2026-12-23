//! API keys, which only the admin's session manages.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{ApiKey, ApiKeyDraft, ApiKeyId, NewApiKey};

use super::extract::{JsonBody, PathParam};
use super::gate::SESSION_COOKIE;
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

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
    request_body = ApiKeyDraft,
    responses(
        (status = 201, description = "The key and its token", body = NewApiKey,
            headers(("Location" = String, description = "The path that revokes the key"))),
        Problems
    )
)]
pub(super) async fn create_api_key(
    State(service): State<Service>,
    jar: CookieJar,
    JsonBody(draft): JsonBody<ApiKeyDraft>,
) -> Result<Created<NewApiKey>, ApiError> {
    let session = jar
        .get(SESSION_COOKIE)
        .ok_or_else(ApiError::unauthenticated)?;
    // The session may have been ended while the body arrived.
    let new = service
        .create_api_key_for_session(session.value(), &draft)
        .await?
        .ok_or_else(ApiError::unauthenticated)?;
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
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError> {
    service.revoke_api_key(ApiKeyId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
