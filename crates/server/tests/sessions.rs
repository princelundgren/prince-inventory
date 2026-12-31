mod common;

use common::service;
use prince_inventory_server::db;
use sqlx::SqlitePool;
use tempfile::TempDir;

async fn pool(dir: &TempDir) -> SqlitePool {
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    db::connect_sqlite(&url).await.unwrap()
}

async fn expire_every_session(pool: &SqlitePool) {
    sqlx::query(
        "UPDATE sessions SET expires_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-1 second')",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_session_is_valid_until_it_is_ended() {
    let (service, _dir) = service().await;

    service.set_first_password(common::PASSWORD).await.unwrap();
    let token = service.start_session().await.unwrap();
    let other = service.start_session().await.unwrap();

    assert_ne!(token, other);
    assert!(service.session_is_valid(&token).await.unwrap());
    assert!(!service.session_is_valid("unknown").await.unwrap());
    for ended in [&token, &token, "unknown"] {
        service.end_session(ended).await.unwrap();
    }
    assert!(!service.session_is_valid(&token).await.unwrap());
    assert!(service.session_is_valid(&other).await.unwrap());
}

#[tokio::test]
async fn a_session_lasts_30_days() {
    let (service, dir) = service().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let token = service.start_session().await.unwrap();
    let pool = pool(&dir).await;

    let days: f64 =
        sqlx::query_scalar("SELECT julianday(expires_at) - julianday('now') FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap();

    let minute = 1.0 / (24.0 * 60.0);
    assert!((days - 30.0).abs() < minute, "{days}");
    expire_every_session(&pool).await;
    assert!(!service.session_is_valid(&token).await.unwrap());
}

#[tokio::test]
async fn starting_a_session_deletes_the_expired_ones() {
    let (service, dir) = service().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    service.start_session().await.unwrap();
    let pool = pool(&dir).await;
    expire_every_session(&pool).await;

    service.start_session().await.unwrap();

    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sessions, 1);
}
