//! The people of the household: listing, adding and removing them, and new join links.

use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use axum_extra::extract::cookie::CookieJar;
use prince_inventory_core::{Confirmation, JoinLink, NewPerson, PersonId, PersonSummary};

use super::extract::{PathParam, SecretBody};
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

/// Make a new join link for a person who has not joined, which ends their old one
#[utoipa::path(
    post,
    path = "/people/{id}/join-link",
    params(("id" = i64, Path, description = "The person")),
    request_body = Confirmation,
    responses((status = 200, description = "The person's new link", body = JoinLink), Problems)
)]
pub(super) async fn new_join_link(
    Extension(sign_in): Extension<SignIn>,
    jar: CookieJar,
    PathParam(id): PathParam<i64>,
    SecretBody(request): SecretBody<Confirmation>,
) -> Result<Json<JoinLink>, ApiError> {
    let link = sign_in.new_join_link(session_of(&jar)?, PersonId(id), request);
    Ok(Json(link.await?))
}

/// Remove another person, whose sessions, API keys and join links stop working
#[utoipa::path(
    post,
    path = "/people/{id}/remove",
    params(("id" = i64, Path, description = "The person")),
    request_body = Confirmation,
    responses((status = 204, description = "The person is removed"), Problems)
)]
pub(super) async fn remove_person(
    Extension(sign_in): Extension<SignIn>,
    jar: CookieJar,
    PathParam(id): PathParam<i64>,
    SecretBody(request): SecretBody<Confirmation>,
) -> Result<StatusCode, ApiError> {
    let removed = sign_in.remove_person(session_of(&jar)?, PersonId(id), request);
    removed.await?;
    Ok(StatusCode::NO_CONTENT)
}
