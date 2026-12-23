//! axum's extractors, refusing with a problem document.

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{FromRequest, FromRequestParts};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

use super::problem::ApiError;

#[derive(FromRequest)]
#[from_request(via(axum::Json), rejection(ApiError))]
pub(super) struct JsonBody<T>(pub(super) T);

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
