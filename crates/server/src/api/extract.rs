//! axum's extractors, refusing with a problem document.

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::de::DeserializeOwned;

use super::gate::require_caller;
use super::problem::ApiError;
use crate::service::Service;

/// The body of a write, taken only if the request still has a caller once it has arrived.
pub(super) struct JsonBody<T>(pub(super) T);

impl<T: DeserializeOwned + Send> FromRequest<Service> for JsonBody<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, service: &Service) -> Result<Self, ApiError> {
        let headers = request.headers().clone();
        let body = Json::<T>::from_request(request, service).await;
        require_caller(service, &headers).await?;
        let Json(value) = body?;
        Ok(Self(value))
    }
}

/// A JSON body with a secret, for a public route: a refusal does not quote it.
#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(UnquotedRejection))]
pub(super) struct SecretBody<T>(pub(super) T);

/// A refused body, without serde's account of it, which quotes values.
pub(super) struct UnquotedRejection(ApiError);

impl From<JsonRejection> for UnquotedRejection {
    fn from(rejection: JsonRejection) -> Self {
        let status = rejection.status();
        let detail = match status {
            StatusCode::PAYLOAD_TOO_LARGE => "the body is too large",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "the Content-Type must be application/json",
            _ => "the body is not the JSON this operation takes",
        };
        Self(ApiError::rejected(status, detail.to_owned()))
    }
}

impl IntoResponse for UnquotedRejection {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Path), rejection(ApiError))]
pub(super) struct PathParam<T>(pub(super) T);

#[derive(FromRequestParts)]
#[from_request(via(axum::extract::Query), rejection(ApiError))]
pub(super) struct QueryParams<T>(pub(super) T);

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}

impl From<PathRejection> for ApiError {
    fn from(rejection: PathRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        Self::rejected(rejection.status(), rejection.body_text())
    }
}
