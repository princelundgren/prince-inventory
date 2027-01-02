//! The HTTP API under `/api/v1`.

mod api_keys;
mod attachments;
mod auth;
mod codes;
mod comments;
mod cross_site;
mod drain;
mod export;
mod extract;
mod fields;
mod gate;
mod health;
mod import;
mod item_filter;
mod items;
mod locations;
mod mcp;
mod passkeys;
mod people;
mod pictures;
mod problem;
mod search;
mod tags;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::middleware;
use axum::routing::any;
use axum::{Extension, Json, Router};
use prince_inventory_core::ProblemDetails;
use tower_http::set_header::SetResponseHeaderLayer;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::service::Service;
use crate::sign_in::SignIn;
use crate::{PublicUrl, ServerOptions};
use gate::{Access, SecuritySchemes, at};

pub(crate) use drain::unread_bodies;
pub(crate) use problem::ApiError;

const MAX_JSON_BODY_BYTES: usize = 2 * 1024 * 1024;
/// For bodies with a password or a code, which stay in memory while they queue for a turn.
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
#[openapi(
    info(title = "PrinceInventory"),
    components(schemas(ProblemDetails)),
    modifiers(&SecuritySchemes)
)]
struct ApiInfo;

/// Every route with its documentation, so that neither can be added without the other. A route
/// outside [`at`] is open to anyone.
fn documented_routes() -> OpenApiRouter<Service> {
    let sign_in = OpenApiRouter::new()
        .routes(routes!(auth::set_up))
        .routes(routes!(auth::log_in))
        .routes(routes!(auth::join_name))
        .routes(routes!(auth::join))
        .routes(routes!(passkeys::start_sign_in))
        .routes(routes!(passkeys::finish_sign_in))
        .route_layer(DefaultBodyLimit::max(MAX_SIGN_IN_BODY_BYTES));
    let public = OpenApiRouter::new()
        .routes(routes!(health::health))
        .routes(routes!(auth::session))
        .merge(sign_in);
    let read = OpenApiRouter::new()
        .routes(routes!(items::list_items))
        .routes(routes!(items::item_ranges))
        .routes(routes!(items::get_item))
        .routes(routes!(items::get_item_by_code))
        .routes(routes!(locations::list_locations))
        .routes(routes!(locations::location_tree))
        .routes(routes!(locations::get_location))
        .routes(routes!(attachments::list_item_attachments))
        .routes(routes!(attachments::list_location_attachments))
        .routes(routes!(attachments::get_attachment))
        .routes(routes!(attachments::download_attachment))
        .routes(routes!(attachments::download_thumbnail))
        .routes(routes!(comments::list_item_comments))
        .routes(routes!(comments::list_location_comments))
        .routes(routes!(comments::get_comment))
        .routes(routes!(fields::list_fields))
        .routes(routes!(fields::get_field))
        .routes(routes!(fields::list_field_values))
        .routes(routes!(search::search_items))
        .routes(routes!(tags::list_tags))
        .routes(routes!(tags::list_tag_counts))
        .routes(routes!(tags::get_tag))
        .routes(routes!(tags::list_item_tags))
        .routes(routes!(pictures::list_pictures))
        .routes(routes!(export::export));
    let write = OpenApiRouter::new()
        .routes(routes!(items::create_item))
        .routes(routes!(items::patch_item, items::delete_item))
        .routes(routes!(items::adjust_quantity))
        .routes(routes!(locations::create_location))
        .routes(routes!(
            locations::patch_location,
            locations::delete_location
        ))
        .routes(routes!(attachments::upload_item_attachment))
        .routes(routes!(attachments::upload_location_attachment))
        .routes(routes!(attachments::delete_attachment))
        .routes(routes!(comments::create_item_comment))
        .routes(routes!(comments::create_location_comment))
        .routes(routes!(comments::edit_comment, comments::delete_comment))
        .routes(routes!(tags::create_tag))
        .routes(routes!(tags::rename_tag, tags::delete_tag))
        .routes(routes!(tags::add_item_tag, tags::remove_item_tag));
    let manage = OpenApiRouter::new()
        .routes(routes!(fields::reorder_fields))
        .routes(routes!(fields::apply_field_preset))
        .routes(routes!(
            fields::create_field,
            fields::update_field,
            fields::delete_field
        ))
        .routes(routes!(import::import_archive))
        .routes(routes!(import::import_homebox));
    let changes = OpenApiRouter::new()
        .routes(routes!(api_keys::list_api_keys, api_keys::create_api_key))
        .routes(routes!(codes::get_codes, codes::turn_codes_on))
        .routes(routes!(codes::start_codes))
        .routes(routes!(codes::replace_recovery_codes))
        .routes(routes!(codes::turn_codes_off))
        .routes(routes!(passkeys::list_passkeys, passkeys::add_passkey))
        .routes(routes!(passkeys::start_passkey))
        .routes(routes!(auth::change_password))
        .routes(routes!(auth::rename_me))
        .routes(routes!(people::list_people, people::add_person))
        .routes(routes!(people::new_join_link))
        .routes(routes!(people::remove_person))
        .route_layer(DefaultBodyLimit::max(MAX_SIGN_IN_BODY_BYTES));
    let admin = OpenApiRouter::new()
        .routes(routes!(auth::log_out))
        .routes(routes!(api_keys::revoke_api_key))
        .routes(routes!(passkeys::remove_passkey))
        .routes(routes!(auth::filter_buttons, auth::set_filter_buttons))
        .merge(changes);
    let v1 = public
        .merge(at(Access::Read, read))
        .merge(at(Access::Write, write))
        .merge(at(Access::Manage, manage))
        .merge(at(Access::Admin, admin));
    OpenApiRouter::with_openapi(ApiInfo::openapi()).nest("/api/v1", v1)
}

/// The paths under `/api` that are no operation, closed like the others.
fn unknown_paths() -> OpenApiRouter<Service> {
    let unknown = any(async || ApiError::unknown_path());
    OpenApiRouter::new()
        .route("/api", unknown.clone())
        .route("/api/", unknown.clone())
        .route("/api/{*rest}", unknown)
}

pub(crate) fn router(
    service: Service,
    options: ServerOptions,
    public_urls: Arc<[PublicUrl]>,
) -> Router {
    // MCP is no operation of the OpenAPI document, so its route is added only here.
    let routes = documented_routes()
        .merge(at(Access::AnyKey, mcp::route(service.clone())))
        .merge(at(Access::Read, unknown_paths()));
    let (router, _) = routes.split_for_parts();
    router
        .method_not_allowed_fallback(gate::method_not_allowed)
        .layer(DefaultBodyLimit::max(MAX_JSON_BODY_BYTES))
        .layer(middleware::from_fn(cross_site::refuse))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(Extension(attachments::Uploads::new(
            options.max_upload_bytes,
        )))
        .layer(Extension(export::Transfers::new()))
        .layer(Extension(import::MaxImportBytes(options.max_import_bytes)))
        .layer(Extension(SignIn::new(
            service.clone(),
            options.setup_token,
            public_urls,
        )))
        .layer(Extension(service.clone()))
        .with_state(service)
}

/// The OpenAPI 3.1 description of the API.
pub fn openapi_document() -> Document {
    documented_routes().into_openapi()
}
