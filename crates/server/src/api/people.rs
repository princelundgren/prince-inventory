//! The people of the household, and adding one.

use axum::extract::State;
use axum::{Extension, Json};
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{JoinLink, NewPerson, PersonSummary};

use super::extract::SecretBody;
use super::gate::session_of;
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;
use crate::sign_in::SignIn;

/// List the people who are not removed, by name
#[utoipa::path(
    get,
    path = "/people",
    responses((status = 200, description = "The people", body = Vec<PersonSummary>), Problems)
)]
pub(super) async fn list_people(
    State(service): State<Service>,
) -> Result<Json<Vec<PersonSummary>>, ApiError> {
    Ok(Json(service.list_people().await?))
}

/// Add a person, who joins by the link in this answer
#[utoipa::path(
    post,
    path = "/people",
    request_body = NewPerson,
    responses(
        (status = 201, description = "The person's link", body = JoinLink,
            headers(("Location" = String, description = "The path of the person"))),
        Problems
    )
)]
pub(super) async fn add_person(
    Extension(sign_in): Extension<SignIn>,
    jar: CookieJar,
    SecretBody(request): SecretBody<NewPerson>,
) -> Result<Created<JoinLink>, ApiError> {
    let link = sign_in.add_person(session_of(&jar)?, request).await?;
    Ok(created(
        format!("/api/v1/people/{}", link.person.id.0),
        link,
    ))
}
