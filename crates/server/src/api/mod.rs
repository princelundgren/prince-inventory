//! The HTTP API under `/api/v1`.

mod health;
mod problem;

use axum::Router;
use utoipa::OpenApi;
use utoipa::openapi::OpenApi as Document;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::service::Service;

pub(crate) use problem::ApiError;

#[derive(OpenApi)]
#[openapi(info(title = "Prince Inventory"))]
struct ApiInfo;

/// Every route with its documentation, so that neither can be added without the other.
fn documented_routes() -> OpenApiRouter<Service> {
    let v1 = OpenApiRouter::new().routes(routes!(health::health));
    OpenApiRouter::with_openapi(ApiInfo::openapi()).nest("/api/v1", v1)
}

pub(crate) fn router(service: Service) -> Router {
    let (router, _) = documented_routes().split_for_parts();
    router
        .method_not_allowed_fallback(async || ApiError::method_not_allowed())
        .with_state(service)
}

/// The OpenAPI 3.1 description of the API.
pub fn openapi_document() -> Document {
    documented_routes().into_openapi()
}
