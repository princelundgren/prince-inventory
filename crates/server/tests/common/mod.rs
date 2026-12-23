use prince_inventory_core::{EntityType, FieldDraft, FieldKey, FieldType, ProblemDetails};
use prince_inventory_server::service::Service;
use prince_inventory_server::{DEFAULT_MAX_UPLOAD_BYTES, ServerOptions, build_router, db};
use reqwest::{Response, header};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tokio::net::TcpListener;

/// A `manage` API key that every database of [`service`] knows, under the name `test suite`.
#[allow(dead_code)]
pub const TEST_KEY: &str = "pinv_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// An HTTP client that sends [`TEST_KEY`].
#[allow(dead_code)]
pub fn http() -> reqwest::Client {
    let key = format!("Bearer {TEST_KEY}").parse().unwrap();
    let headers = header::HeaderMap::from_iter([(header::AUTHORIZATION, key)]);
    reqwest::Client::builder()
        .default_headers(headers)
        .build()
        .unwrap()
}

/// A service on a file database; the directory is removed when dropped.
pub async fn service() -> (Service, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    db::migrate(&pool).await.unwrap();
    let digest: String = Sha256::digest(TEST_KEY)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    sqlx::query(
        "INSERT INTO api_keys (name, scope, token_hash) VALUES ('test suite', 'manage', ?)",
    )
    .bind(digest)
    .execute(&pool)
    .await
    .unwrap();
    let service = Service::open(pool, dir.path().join("attachments")).unwrap();
    (service, dir)
}

/// Adds a field of a type that needs nothing but a name.
#[allow(dead_code)]
pub async fn define(service: &Service, entity: EntityType, key: &str, field_type: FieldType) {
    let draft = FieldDraft::new(key, field_type);
    let key = FieldKey::parse(key).unwrap();
    service.create_field(entity, &key, &draft).await.unwrap();
}

/// The API served on a free port over a fresh database, with its base URL ending in `/api/v1`.
#[allow(dead_code)]
pub async fn serve() -> (String, Service, TempDir) {
    serve_with_upload_limit(DEFAULT_MAX_UPLOAD_BYTES).await
}

/// As [`serve`], taking files of at most `max_upload_bytes`.
#[allow(dead_code)]
pub async fn serve_with_upload_limit(max_upload_bytes: u64) -> (String, Service, TempDir) {
    serve_with(ServerOptions {
        max_upload_bytes,
        ..ServerOptions::default()
    })
    .await
}

/// As [`serve`], with these options.
#[allow(dead_code)]
pub async fn serve_with(options: ServerOptions) -> (String, Service, TempDir) {
    let (service, dir) = service().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/v1", listener.local_addr().unwrap());
    let router = build_router(service.clone(), options);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (base, service, dir)
}

/// Checks that the answer is a problem document with this status and code, and returns it.
#[allow(dead_code)]
pub async fn problem(response: Response, status: u16, code: &str) -> ProblemDetails {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let problem: ProblemDetails = response.json().await.unwrap();
    assert_eq!((problem.status, problem.code.as_str()), (status, code));
    assert_eq!(problem.problem_type, "about:blank");
    problem
}
