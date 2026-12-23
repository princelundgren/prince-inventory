//! The HTTP API under `/api/v1`.

mod attachments;
mod auth;
mod cross_site;
mod drain;
mod extract;
mod fields;
mod gate;
mod health;
mod items;
mod locations;
mod problem;
mod search;
mod tags;

use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderName, StatusCode, header};
use axum::middleware;
use axum::{Extension, Json, Router};
use prince_inventory_core::ProblemDetails;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::ServerOptions;
use crate::service::Service;
use crate::sign_in::SignIn;

pub(crate) use drain::unread_bodies;
pub(crate) use problem::ApiError;

const MAX_JSON_BODY_BYTES: usize = 2 * 1024 * 1024;
/// For setup and sign-in, whose bodies stay in memory while they queue, caller or not.
const MAX_SIGN_IN_BODY_BYTES: usize = 8 * 1024;

/// The answer to creating a record: 201 with its path in `Location`.
type Created<T> = (StatusCode, [(HeaderName, String); 1], Json<T>);

fn created<T>(path: String, record: T) -> Created<T> {
    (
        StatusCode::CREATED,
        [(header::LOCATION, path)],
        Json(record),
    )
}

#[derive(OpenApi)]
#[openapi(info(title = "Prince Inventory"), components(schemas(ProblemDetails)))]
struct ApiInfo;

/// Every route with its documentation, so that neither can be added without the other.
fn documented_routes() -> OpenApiRouter<Service> {
    let sign_in = OpenApiRouter::new()
        .routes(routes!(auth::set_up))
        .routes(routes!(auth::log_in))
        .route_layer(DefaultBodyLimit::max(MAX_SIGN_IN_BODY_BYTES));
    let v1 = OpenApiRouter::new()
        .routes(routes!(health::health))
        .routes(routes!(auth::session))
        .routes(routes!(auth::log_out))
        .merge(sign_in)
        .routes(routes!(items::list_items, items::create_item))
        .routes(routes!(
            items::get_item,
            items::patch_item,
            items::delete_item
        ))
        .routes(routes!(items::adjust_quantity))
        .routes(routes!(
            locations::list_locations,
            locations::create_location
        ))
        .routes(routes!(locations::location_tree))
        .routes(routes!(
            locations::get_location,
            locations::patch_location,
            locations::delete_location
        ))
        .routes(routes!(
            attachments::list_item_attachments,
            attachments::upload_item_attachment
        ))
        .routes(routes!(
            attachments::list_location_attachments,
            attachments::upload_location_attachment
        ))
        .routes(routes!(
            attachments::get_attachment,
            attachments::delete_attachment
        ))
        .routes(routes!(attachments::download_attachment))
        .routes(routes!(fields::list_fields))
        .routes(routes!(fields::apply_field_preset))
        .routes(routes!(
            fields::get_field,
            fields::create_field,
            fields::update_field,
            fields::delete_field
        ))
        .routes(routes!(search::search_items))
        .routes(routes!(tags::list_tags, tags::create_tag))
        .routes(routes!(tags::get_tag, tags::rename_tag, tags::delete_tag))
        .routes(routes!(tags::list_item_tags))
        .routes(routes!(tags::add_item_tag, tags::remove_item_tag));
    OpenApiRouter::with_openapi(ApiInfo::openapi()).nest("/api/v1", v1)
}

pub(crate) fn router(service: Service, options: ServerOptions) -> Router {
    let (router, _) = documented_routes().split_for_parts();
    router
        .method_not_allowed_fallback(async || ApiError::method_not_allowed())
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY_BYTES))
        .layer(middleware::from_fn(cross_site::refuse))
        .layer(Extension(attachments::Uploads::new(
            options.max_upload_bytes,
        )))
        .layer(Extension(SignIn::new(service.clone(), options.setup_token)))
        .with_state(service)
}

/// The OpenAPI 3.1 description of the API.
pub fn openapi_document() -> Document {
    documented_routes().into_openapi()
}
