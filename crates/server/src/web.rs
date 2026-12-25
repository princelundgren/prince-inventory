use std::borrow::Cow;

use axum::http::{Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct WebAssets;

pub async fn static_or_spa(method: Method, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if method != Method::GET && method != Method::HEAD {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "GET, HEAD")],
        )
            .into_response();
    }

    if !path.is_empty()
        && let Some(asset) = WebAssets::get(path)
    {
        return asset_response(&method, path, asset.data);
    }

    // A client that looks for metadata there would take the page for it.
    if path.starts_with(".well-known/") {
        return StatusCode::NOT_FOUND.into_response();
    }

    match WebAssets::get("index.html") {
        Some(index) => asset_response(&method, "index.html", index.data),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn asset_response(method: &Method, path: &str, body: Cow<'static, [u8]>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    if *method == Method::HEAD {
        return (
            [
                (header::CONTENT_TYPE, mime.as_ref().to_owned()),
                (header::CONTENT_LENGTH, body.len().to_string()),
            ],
            axum::body::Body::empty(),
        )
            .into_response();
    }
    ([(header::CONTENT_TYPE, mime.as_ref())], body).into_response()
}
