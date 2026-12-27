use std::fs;
use std::path::PathBuf;

use prince_inventory_client::InventoryClient;
use prince_inventory_server::service::Service;
use prince_inventory_server::{ServerOptions, build_router, db};
use sqlx::SqlitePool;
use tokio::net::TcpListener;

struct TempDbFile(PathBuf);

impl Drop for TempDbFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

/// The router, and the directory that has to outlive it.
fn router(pool: SqlitePool) -> (axum::Router, tempfile::TempDir) {
    let attachments = tempfile::tempdir().unwrap();
    let service = Service::open(pool, attachments.path()).unwrap();
    (build_router(service, ServerOptions::default()), attachments)
}

#[tokio::test]
async fn health_endpoint_and_sqlite_pragmas() {
    let db_path = std::env::temp_dir().join(format!("prince-inv-health-{}.db", std::process::id()));
    let _cleanup = TempDbFile(db_path.clone());
    let db_url = format!("sqlite://{}", db_path.display());

    let pool = db::connect_sqlite(&db_url).await.unwrap();

    let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys;")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(foreign_keys, 1);

    let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode;")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

    let busy_timeout: i64 = sqlx::query_scalar("PRAGMA busy_timeout;")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(busy_timeout, 5000);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let (router, _attachments) = router(pool);
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = InventoryClient::new(format!("http://{addr}"), None).unwrap();
    let health = client.health().await.unwrap();
    assert_eq!(health.status, "ok");
    assert_eq!(health.version, env!("CARGO_PKG_VERSION"));

    server.abort();
    let _ = server.await;
}

#[tokio::test]
async fn health_returns_503_when_pool_is_closed() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    pool.close().await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let (router, _attachments) = router(pool);
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = InventoryClient::new(format!("http://{addr}"), None).unwrap();
    assert_eq!(client.health().await.unwrap().status, "unavailable");
    let answer = reqwest::get(format!("http://{addr}/api/v1/health")).await;
    assert_eq!(answer.unwrap().status(), 503);

    server.abort();
}

#[tokio::test]
async fn in_memory_pool_uses_single_persistent_connection() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    assert_eq!(pool.options().get_max_connections(), 1);
    assert!(pool.options().get_idle_timeout().is_none());
    assert!(pool.options().get_max_lifetime().is_none());

    sqlx::query("CREATE TABLE probe (id INTEGER PRIMARY KEY)")
        .execute(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM probe")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn client_sends_bearer_token_only_when_configured() {
    use std::sync::{Arc, Mutex};

    use axum::extract::State;
    use axum::http::HeaderMap;
    use axum::routing::get;
    use axum::{Json, Router};

    let seen = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
    let state = Arc::clone(&seen);
    let app = Router::new()
        .route(
            "/api/v1/health",
            get(
                |State(seen): State<Arc<Mutex<Vec<Option<String>>>>>, headers: HeaderMap| async move {
                    let auth = headers
                        .get(axum::http::header::AUTHORIZATION)
                        .map(|v| v.to_str().unwrap().to_owned());
                    seen.lock().unwrap().push(auth);
                    Json(prince_inventory_core::HealthStatus {
                        status: "ok".to_owned(),
                        version: env!("CARGO_PKG_VERSION").to_owned(),
                    })
                },
            ),
        )
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let authed =
        InventoryClient::new(format!("http://{addr}"), Some("pinv_test_token".to_owned())).unwrap();
    authed.health().await.unwrap();

    let anon = InventoryClient::new(format!("http://{addr}"), None).unwrap();
    anon.health().await.unwrap();

    server.abort();
    assert_eq!(
        *seen.lock().unwrap(),
        vec![Some("Bearer pinv_test_token".to_owned()), None]
    );
}

#[cfg(feature = "embed-web")]
#[tokio::test]
async fn embedded_web_serves_spa_and_rejects_missing_api_or_post() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let (router, _attachments) = router(pool);
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let http = reqwest::Client::new();
    let base = format!("http://{addr}");

    let root = http.get(format!("{base}/")).send().await.unwrap();
    assert_eq!(root.status(), 200);
    assert!(
        root.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("text/html"))
    );
    let html = root.text().await.unwrap();
    let asset_path = html
        .split("src=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("index.html should reference a built script asset");
    let asset = http
        .get(format!("{base}{asset_path}"))
        .send()
        .await
        .unwrap();
    assert_eq!(asset.status(), 200);
    assert!(
        asset
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("javascript"))
    );

    let logo = http.get(format!("{base}/logo.svg")).send().await.unwrap();
    assert_eq!(
        logo.headers()[reqwest::header::CONTENT_TYPE],
        "image/svg+xml"
    );

    let spa_route = http.get(format!("{base}/items/42")).send().await.unwrap();
    assert_eq!(spa_route.status(), 200);
    assert!(spa_route.text().await.unwrap().contains("PrinceInventory"));

    let missing_api = http
        .get(format!("{base}/api/missing"))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_api.status(), 401);
    assert_eq!(
        missing_api.headers()[reqwest::header::CONTENT_TYPE],
        "application/problem+json"
    );

    let missing_metadata = http
        .get(format!("{base}/.well-known/oauth-protected-resource"))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_metadata.status(), 404);

    let head_root = http.head(format!("{base}/")).send().await.unwrap();
    assert_eq!(head_root.status(), 200);
    assert!(
        head_root
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<usize>().ok())
            .is_some_and(|n| n > 0)
    );
    assert!(head_root.bytes().await.unwrap().is_empty());

    let post_missing = http.post(format!("{base}/missing")).send().await.unwrap();
    assert_eq!(post_missing.status(), 405);
    assert_eq!(
        post_missing
            .headers()
            .get(reqwest::header::ALLOW)
            .and_then(|v| v.to_str().ok()),
        Some("GET, HEAD")
    );

    server.abort();
}
