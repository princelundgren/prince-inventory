use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use prince_inventory_core::{ProblemDetails, ValidationError};
use utoipa::IntoResponses;

use crate::service::ServiceError;
use crate::sign_in::SignInError;

const PROBLEM_JSON: &str = "application/problem+json";

/// Documents the error answers of an operation.
#[derive(IntoResponses)]
#[response(
    status = "default",
    description = "The request did not happen",
    content_type = "application/problem+json"
)]
#[allow(dead_code)]
pub(super) struct Problems(ProblemDetails);

/// Why a request did not happen, answered as a problem document.
pub(crate) struct ApiError {
    status: StatusCode,
    code: &'static str,
    detail: String,
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            status,
            code,
            detail: detail.into(),
        }
    }

    pub(crate) fn unknown_path() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "there is no such path")
    }

    pub(crate) fn method_not_allowed() -> Self {
        Self::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "the path does not take this method",
        )
    }

    pub(super) fn unauthenticated() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "sign in, or send an API key as a bearer token",
        )
    }

    pub(super) fn insufficient_scope() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "insufficient_scope",
            "this API key may not do that",
        )
    }

    pub(crate) fn unknown_host() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "unknown_host",
            "the server is not known by this host name; add it with --public-url",
        )
    }

    pub(super) fn cross_site() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "cross_site_request",
            "a browser may only change things from the pages of this server",
        )
    }

    /// The stable `code` and the message, for an answer that is no problem document.
    pub(super) fn into_code_and_detail(self) -> (&'static str, String) {
        (self.code, self.detail)
    }

    /// A request an extractor refused.
    pub(super) fn rejected(status: StatusCode, detail: String) -> Self {
        let code = match status {
            StatusCode::PAYLOAD_TOO_LARGE => "payload_too_large",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "unsupported_media_type",
            StatusCode::UNPROCESSABLE_ENTITY => "validation",
            status if status.is_server_error() => return Self::internal(&detail),
            _ => "invalid_request",
        };
        Self::new(status, code, detail)
    }

    pub(super) fn upload_too_large(limit: u64) -> Self {
        let detail = format!("a file can be at most {limit} bytes");
        Self::rejected(StatusCode::PAYLOAD_TOO_LARGE, detail)
    }

    pub(super) fn too_many_uploads() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "busy",
            "too many uploads are running; try again shortly",
        )
    }

    pub(super) fn transfer_running() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "busy",
            "an export or import is running; try again later",
        )
    }

    pub(super) fn body_unreadable(error: &axum::Error) -> Self {
        let detail = format!("the body could not be read: {error}");
        Self::rejected(StatusCode::BAD_REQUEST, detail)
    }

    pub(super) fn body_too_slow() -> Self {
        Self::new(
            StatusCode::REQUEST_TIMEOUT,
            "request_timeout",
            "the body did not arrive in time",
        )
    }

    /// Logs the cause, which the client is not told.
    fn internal(cause: &dyn std::fmt::Debug) -> Self {
        tracing::error!(error = ?cause, "request failed");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "internal server error",
        )
    }
}

impl From<ValidationError> for ApiError {
    fn from(error: ValidationError) -> Self {
        ServiceError::from(error).into()
    }
}

impl From<ServiceError> for ApiError {
    fn from(error: ServiceError) -> Self {
        use ServiceError as E;
        let (status, code) = match &error {
            E::NotFound { .. } | E::CodeNotFound | E::FieldNotFound { .. } => {
                (StatusCode::NOT_FOUND, "not_found")
            }
            E::Validation(_) => (StatusCode::UNPROCESSABLE_ENTITY, "validation"),
            E::DamagedData(_) => (StatusCode::CONFLICT, "damaged_data"),
            E::InvalidArchive(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_archive"),
            E::InvalidHomeboxFile(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_homebox_file"),
            E::ArchiveTooLarge(_) => (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
            E::InventoryNotEmpty => (StatusCode::CONFLICT, "inventory_not_empty"),
            E::CallerGone => return Self::unauthenticated(),
            E::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            E::Cycle { .. } => (StatusCode::CONFLICT, "cycle"),
            E::NotEmpty { .. } => (StatusCode::CONFLICT, "not_empty"),
            E::FieldHasValues { .. } => (StatusCode::CONFLICT, "field_has_values"),
            E::IncompatibleValues { .. } => (StatusCode::CONFLICT, "incompatible_values"),
            E::InsufficientQuantity { .. } => (StatusCode::CONFLICT, "insufficient_quantity"),
            E::QuantityOverflow { .. } => (StatusCode::CONFLICT, "quantity_overflow"),
            E::NotAnImage => (StatusCode::UNPROCESSABLE_ENTITY, "not_an_image"),
            E::ThumbnailsBusy => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
            E::Database(cause) => return Self::internal(cause),
            E::DirectoryInUse(_) | E::AttachmentsDirectory { .. } => {
                return Self::internal(&error);
            }
            E::Storage(cause) => return Self::internal(cause),
            E::Random(cause) => return Self::internal(cause),
        };
        Self::new(status, code, error.to_string())
    }
}

impl From<SignInError> for ApiError {
    fn from(error: SignInError) -> Self {
        use SignInError as E;
        let (status, code) = match error {
            E::Busy => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
            E::WrongPassword => (StatusCode::UNAUTHORIZED, "wrong_password"),
            E::WrongSetupToken => (StatusCode::UNAUTHORIZED, "wrong_setup_token"),
            E::JoinLinkInvalid => (StatusCode::UNAUTHORIZED, "join_link_invalid"),
            E::SetupRequired => (StatusCode::CONFLICT, "setup_required"),
            E::AlreadySetUp => (StatusCode::CONFLICT, "already_set_up"),
            E::SessionEnded => return Self::unauthenticated(),
            E::CodeRequired => (StatusCode::UNAUTHORIZED, "code_required"),
            E::WrongCode | E::WrongFirstCode => (StatusCode::UNAUTHORIZED, "wrong_code"),
            E::CodesLocked => (StatusCode::UNAUTHORIZED, "codes_locked"),
            E::CodesNotStarted => (StatusCode::CONFLICT, "codes_not_started"),
            E::NoPasskeysHere | E::NoPasskeyForHost => {
                (StatusCode::CONFLICT, "passkeys_unavailable")
            }
            E::PasskeyNotStarted => (StatusCode::CONFLICT, "passkey_not_started"),
            E::PasskeyRefused => (StatusCode::UNAUTHORIZED, "passkey_refused"),
            E::Service(error) => return error.into(),
        };
        Self::new(status, code, error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let problem = ProblemDetails {
            problem_type: "about:blank".to_owned(),
            title: self.status.canonical_reason().unwrap_or("Error").to_owned(),
            status: self.status.as_u16(),
            detail: self.detail,
            code: self.code.to_owned(),
        };
        let mut response = (
            self.status,
            [(header::CONTENT_TYPE, PROBLEM_JSON)],
            Json(problem),
        )
            .into_response();
        if self.status == StatusCode::SERVICE_UNAVAILABLE {
            let seconds = HeaderValue::from_static("5");
            response.headers_mut().insert(header::RETRY_AFTER, seconds);
        }
        if self.status == StatusCode::UNAUTHORIZED {
            let scheme = HeaderValue::from_static("Bearer");
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, scheme);
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_thumbnail_queue_asks_to_retry() {
        let error = ApiError::from(ServiceError::ThumbnailsBusy);
        assert_eq!(error.code, "busy");

        let response = error.into_response();

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(response.headers().contains_key(header::RETRY_AFTER));
    }
}
