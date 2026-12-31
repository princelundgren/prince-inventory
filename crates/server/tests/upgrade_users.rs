//! The upgrade that turns the one admin password into a person.

use prince_inventory_server::db;
use sqlx::SqlitePool;

/// Each credential row as it was stored, without its owner.
const CREDENTIALS: [(&str, &str); 5] = [
    ("sessions", "json_array(token_hash, expires_at)"),
    (
        "codes",
        "json_array(hex(secret), last_step, wrong_in_a_row)",
    ),
    ("recovery_codes", "json_array(code_hash)"),
    (
        "passkeys",
        "json_array(id, name, host, hex(credential_id), credential, counter, created_at, \
         last_used_at)",
    ),
    (
        "api_keys",
        "json_array(id, name, scope, token_hash, created_at)",
    ),
];

/// `id`, `name`, `name_key`, `password_hash` and `passkey_user_id`.
type Person = (i64, String, String, Option<String>, Option<Vec<u8>>);

async fn database_before_people() -> SqlitePool {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    sqlx::migrate!().run_to(9, &pool).await.unwrap();
    pool
}

async fn run(pool: &SqlitePool, statements: &[&'static str]) {
    for &sql in statements {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
}

async fn stored(pool: &SqlitePool) -> Vec<Vec<String>> {
    let mut tables = Vec::new();
    for (table, columns) in CREDENTIALS {
        let sql = sqlx::AssertSqlSafe(format!("SELECT {columns} FROM {table} ORDER BY 1"));
        tables.push(sqlx::query_scalar(sql).fetch_all(pool).await.unwrap());
    }
    tables
}

async fn owners(pool: &SqlitePool, table: &str) -> Vec<Option<i64>> {
    let sql = sqlx::AssertSqlSafe(format!("SELECT user_id FROM {table}"));
    sqlx::query_scalar(sql).fetch_all(pool).await.unwrap()
}

#[tokio::test]
async fn the_admin_becomes_a_person_who_owns_every_credential() {
    let pool = database_before_people().await;
    run(
        &pool,
        &[
            "INSERT INTO admin (id, password_hash, passkey_user_id) VALUES (1, 'hash', x'0102')",
            "INSERT INTO sessions (token_hash, expires_at) VALUES ('session', '9999')",
            "INSERT INTO codes (id, secret, last_step, wrong_in_a_row) VALUES (1, x'03', 4, 5)",
            "INSERT INTO recovery_codes (code_hash) VALUES ('recovery')",
            "INSERT INTO passkeys (name, host, credential_id, credential, counter, last_used_at) \
             VALUES ('phone', 'localhost', x'06', '{}', 7, '2000-01-01T00:00:00.000Z')",
            "INSERT INTO passkeys (name, host, credential_id, credential) \
             VALUES ('removed', 'localhost', x'08', '{}')",
            "DELETE FROM passkeys WHERE name = 'removed'",
            "INSERT INTO api_keys (name, scope, token_hash) VALUES ('tablet', 'read', 'key')",
        ],
    )
    .await;
    let before = stored(&pool).await;

    db::migrate(&pool).await.unwrap();

    let people: Vec<Person> =
        sqlx::query_as("SELECT id, name, name_key, password_hash, passkey_user_id FROM users")
            .fetch_all(&pool)
            .await
            .unwrap();
    let admin = (
        1,
        "admin".to_owned(),
        "admin".to_owned(),
        Some("hash".to_owned()),
        Some(vec![1, 2]),
    );
    assert_eq!(people, [admin]);
    assert_eq!(stored(&pool).await, before);
    for (table, _) in CREDENTIALS {
        assert_eq!(owners(&pool, table).await, [Some(1)], "{table}");
    }
    let next_passkey_id: i64 = sqlx::query_scalar(
        "INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
         VALUES (1, 'key', 'localhost', x'09', '{}') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        next_passkey_id, 3,
        "the ID of a removed passkey is not reused"
    );
    let broken = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(broken.is_empty());
}

#[tokio::test]
async fn without_a_password_there_is_no_person_and_a_key_has_no_owner() {
    let pool = database_before_people().await;
    run(
        &pool,
        &["INSERT INTO api_keys (name, scope, token_hash) VALUES ('tablet', 'read', 'key')"],
    )
    .await;

    db::migrate(&pool).await.unwrap();

    let people: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(people, 0);
    assert_eq!(owners(&pool, "api_keys").await, [None]);
}

async fn comment_authors_after_upgrading(statements: &[&'static str]) -> Vec<Option<i64>> {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    sqlx::migrate!().run_to(10, &pool).await.unwrap();
    run(&pool, statements).await;
    run(
        &pool,
        &["INSERT INTO comments (entity_type, entity_id, body) VALUES ('item', 1, 'Oiled')"],
    )
    .await;

    db::migrate(&pool).await.unwrap();

    sqlx::query_scalar("SELECT author_id FROM comments")
        .fetch_all(&pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn old_comments_are_by_the_first_person() {
    let authors = comment_authors_after_upgrading(&[
        "INSERT INTO users (id, name, name_key) VALUES (1, 'Ann', 'ann')",
        "INSERT INTO items (id, name) VALUES (1, 'Drill')",
    ])
    .await;

    assert_eq!(authors, [Some(1)]);
}

#[tokio::test]
async fn without_a_person_old_comments_have_no_author() {
    let authors =
        comment_authors_after_upgrading(&["INSERT INTO items (id, name) VALUES (1, 'Drill')"])
            .await;

    assert_eq!(authors, [None]);
}
