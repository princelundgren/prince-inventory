use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use prince_inventory_core::{
    Comment, CommentDraft, CommentId, CommentTarget, ItemId, LocationId, Page, PageRequest,
};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::{JsonBody, PathParam, QueryParams};
use super::gate::credential;
use super::problem::{ApiError, Problems};
use super::{Created, created};
use crate::service::Service;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct CommentListQuery {
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many records to skip
    offset: Option<i64>,
}

async fn list(
    service: &Service,
    target: CommentTarget,
    query: CommentListQuery,
) -> Result<Json<Page<Comment>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    Ok(Json(service.list_comments(target, page).await?))
}

async fn create(
    service: &Service,
    headers: &HeaderMap,
    target: CommentTarget,
    draft: CommentDraft,
) -> Result<Created<Comment>, ApiError> {
    let author = service.person_of(credential(headers)).await?;
    let comment = service
        .create_comment_by(author, target, &draft.body)
        .await?;
    let path = format!("/api/v1/comments/{}", comment.id.0);
    Ok(created(path, comment))
}

/// Add a comment to an item
#[utoipa::path(
    post,
    path = "/items/{id}/comments",
    params(("id" = i64, Path, description = "The item")),
    request_body = CommentDraft,
    responses(
        (status = 201, description = "The stored comment", body = Comment,
            headers(("Location" = String, description = "The path of the comment"))),
        Problems
    )
)]
pub(super) async fn create_item_comment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    headers: HeaderMap,
    JsonBody(draft): JsonBody<CommentDraft>,
) -> Result<Created<Comment>, ApiError> {
    create(&service, &headers, CommentTarget::Item(ItemId(id)), draft).await
}

/// List the comments of an item, oldest first
#[utoipa::path(
    get,
    path = "/items/{id}/comments",
    params(("id" = i64, Path, description = "The item"), CommentListQuery),
    responses(
        (status = 200, description = "One page of comments", body = Page<Comment>),
        Problems
    )
)]
pub(super) async fn list_item_comments(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<CommentListQuery>,
) -> Result<Json<Page<Comment>>, ApiError> {
    list(&service, CommentTarget::Item(ItemId(id)), query).await
}

/// Add a comment to a location
#[utoipa::path(
    post,
    path = "/locations/{id}/comments",
    params(("id" = i64, Path, description = "The location")),
    request_body = CommentDraft,
    responses(
        (status = 201, description = "The stored comment", body = Comment,
            headers(("Location" = String, description = "The path of the comment"))),
        Problems
    )
)]
pub(super) async fn create_location_comment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    headers: HeaderMap,
    JsonBody(draft): JsonBody<CommentDraft>,
) -> Result<Created<Comment>, ApiError> {
    create(
        &service,
        &headers,
        CommentTarget::Location(LocationId(id)),
        draft,
    )
    .await
}

/// List the comments of a location, oldest first
#[utoipa::path(
    get,
    path = "/locations/{id}/comments",
    params(("id" = i64, Path, description = "The location"), CommentListQuery),
    responses(
        (status = 200, description = "One page of comments", body = Page<Comment>),
        Problems
    )
)]
pub(super) async fn list_location_comments(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    QueryParams(query): QueryParams<CommentListQuery>,
) -> Result<Json<Page<Comment>>, ApiError> {
    list(&service, CommentTarget::Location(LocationId(id)), query).await
}

/// Read a comment
#[utoipa::path(
    get,
    path = "/comments/{id}",
    params(("id" = i64, Path, description = "The comment")),
    responses((status = 200, description = "The comment", body = Comment), Problems)
)]
pub(super) async fn get_comment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<Comment>, ApiError> {
    Ok(Json(service.get_comment(CommentId(id)).await?))
}

/// Edit a comment
#[utoipa::path(
    patch,
    path = "/comments/{id}",
    params(("id" = i64, Path, description = "The comment")),
    request_body = CommentDraft,
    responses((status = 200, description = "The edited comment", body = Comment), Problems)
)]
pub(super) async fn edit_comment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
    JsonBody(draft): JsonBody<CommentDraft>,
) -> Result<Json<Comment>, ApiError> {
    Ok(Json(
        service.edit_comment(CommentId(id), &draft.body).await?,
    ))
}

/// Delete a comment
#[utoipa::path(
    delete,
    path = "/comments/{id}",
    params(("id" = i64, Path, description = "The comment")),
    responses((status = 204, description = "The comment is gone"), Problems)
)]
pub(super) async fn delete_comment(
    State(service): State<Service>,
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError> {
    service.delete_comment(CommentId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
