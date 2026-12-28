//! axum's extractors, refusing with a problem document.

use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::{HeaderMap, StatusCode, header};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use tokio::time::timeout;

use super::gate::require_caller;
use super::problem::ApiError;
use crate::service::Service;

const JSON_BODY_TIMEOUT: Duration = Duration::from_secs(60);

/// axum's verdict on a JSON body, if the body arrives within [`JSON_BODY_TIMEOUT`].
async fn receive_json<T: DeserializeOwned>(
    request: Request,
    service: &Service,
) -> Result<Result<Json<T>, JsonRejection>, ApiError> {
    timeout(JSON_BODY_TIMEOUT, Json::from_request(request, service))
        .await
        .map_err(|_| ApiError::body_too_slow())
}

/// A JSON body for a handler that reads it itself, with the limits of the others.
pub(super) struct RawJsonBody(pub(super) Bytes);

impl<S: Send + Sync> FromRequest<S> for RawJsonBody {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, ApiError> {
        let body = timeout(JSON_BODY_TIMEOUT, Bytes::from_request(request, state))
            .await
            .map_err(|_| ApiError::body_too_slow())?;
        Ok(Self(body?))
    }
}

/// The body of a write, taken only if the request still has a caller once it has arrived.
pub(super) struct JsonBody<T>(pub(super) T);

impl<T: DeserializeOwned + Send> FromRequest<Service> for JsonBody<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, service: &Service) -> Result<Self, ApiError> {
        let headers = request.headers().clone();
        let body = receive_json(request, service).await?;
        require_caller(service, &headers).await?;
        let Json(value) = body?;
        Ok(Self(value))
    }
}

/// A JSON body with a secret: a refusal does not quote it. It asks for no caller, which the
/// handler's turn does for a change to how to sign in.
pub(super) struct SecretBody<T>(pub(super) T);

impl<T: DeserializeOwned + Send> FromRequest<Service> for SecretBody<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, service: &Service) -> Result<Self, ApiError> {
        let body = receive_json(request, service).await?;
        let Json(value) = body.map_err(|rejection| unquoted(&rejection))?;
        Ok(Self(value))
    }
}

/// A refused body, without serde's account of it, which quotes values.
fn unquoted(rejection: &JsonRejection) -> ApiError {
    let status = rejection.status();
    let detail = match status {
        StatusCode::PAYLOAD_TOO_LARGE => "the body is too large",
        StatusCode::UNSUPPORTED_MEDIA_TYPE => "the Content-Type must be application/json",
        _ => "the body is not the JSON this operation takes",
    };
    ApiError::rejected(status, detail.to_owned())
}

#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(ApiError))]
pub(super) struct PathParam<T>(pub(super) T);

#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(ApiError))]
pub(super) struct QueryParams<T>(pub(super) T);

/// Like [`QueryParams`], for a query with parameters that can be given more than once. An `Option`
/// in it needs [`given`].
#[derive(FromRequestParts)]
#[from_request(via(axum_extra::extract::Query), rejection(ApiError))]
pub(super) struct FormQuery<T>(pub(super) T);

/// Reads a parameter or member that is there, so that an empty or null one is refused and not taken
/// as left out.
pub(super) fn given<'de, D, T>(value: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(value).map(Some)
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}

impl From<BytesRejection> for ApiError {
    fn from(rejection: BytesRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}

impl From<PathRejection> for ApiError {
    fn from(rejection: PathRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}

impl From<axum_extra::extract::QueryRejection> for ApiError {
    fn from(rejection: axum_extra::extract::QueryRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}

/// The size a client says its body has.
pub(super) fn declared_length(headers: &HeaderMap) -> Option<u64> {
    let length = headers.get(header::CONTENT_LENGTH)?;
    length.to_str().ok()?.parse().ok()
}
