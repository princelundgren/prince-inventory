use serde::{Deserialize, Serialize};

/// The body of an error answer, RFC 9457, sent as `application/problem+json`.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProblemDetails {
    /// Always `about:blank`: `code` tells the errors apart.
    #[serde(rename = "type")]
    pub problem_type: String,
    /// The status phrase.
    pub title: String,
    pub status: u16,
    /// What went wrong, for a person to read.
    pub detail: String,
    /// A stable snake_case name for the kind of error.
    pub code: String,
}
