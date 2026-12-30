use prince_inventory_core::Filename;
use prince_inventory_server::db;

#[tokio::test]
async fn every_pooled_connection_has_the_pragmas() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();

    let mut held = Vec::new();
    for _ in 0..pool.options().get_max_connections() {
        held.push(pool.acquire().await.unwrap());
    }

    assert!(held.len() > 1);
    for connection in &mut held {
        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        let busy_timeout: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        assert_eq!(journal_mode, "wal");
        assert_eq!(foreign_keys, 1);
        assert_eq!(busy_timeout, 5000);
    }
}

#[tokio::test]
async fn migrations_run_twice_and_create_the_tables() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();

    db::migrate(&pool).await.unwrap();
    db::migrate(&pool).await.unwrap();

    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM pragma_table_list WHERE schema = 'main' AND strict = 1 ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        [
            "admin",
            "api_keys",
            "attachments",
            "codes",
            "comments",
            "extra_field_definitions",
            "item_tags",
            "items",
            "locations",
            "passkeys",
            "pending_blobs",
            "recovery_codes",
            "sessions",
            "tags",
        ]
    );
}

#[tokio::test]
async fn stored_file_names_lose_the_characters_that_reorder_text() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    sqlx::migrate!().run_to(3, &pool).await.unwrap();
    let reordering = ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}');
    let stored: String = "å"
        .chars()
        .chain(reordering)
        .chain("fdp.exe".chars())
        .collect();
    sqlx::query(
        "INSERT INTO attachments \
         (entity_type, entity_id, filename, mime_type, sha256, size_bytes) \
         VALUES ('item', 1, ?, 'text/plain', ?, 0)",
    )
    .bind(stored)
    .bind("0a".repeat(32))
    .execute(&pool)
    .await
    .unwrap();

    db::migrate(&pool).await.unwrap();

    let name: String = sqlx::query_scalar("SELECT filename FROM attachments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(name, format!("å{}fdp.exe", "\u{fffd}".repeat(9)));
    assert!(Filename::parse(&name).is_ok());
}

#[tokio::test]
async fn an_item_that_showed_a_photo_loses_the_picture_it_hid() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    sqlx::migrate!().run_to(8, &pool).await.unwrap();
    for (name, mime) in [
        ("photo", Some("IMAGE/JPEG; q=1")),
        ("manual", Some("application/pdf")),
        ("bare", None),
    ] {
        let id = sqlx::query("INSERT INTO items (name, picture) VALUES (?, 'saw')")
            .bind(name)
            .execute(&pool)
            .await
            .unwrap()
            .last_insert_rowid();
        if let Some(mime) = mime {
            sqlx::query(
                "INSERT INTO attachments \
                 (entity_type, entity_id, filename, mime_type, sha256, size_bytes) \
                 VALUES ('item', ?, 'a', ?, ?, 0)",
            )
            .bind(id)
            .bind(mime)
            .bind("0a".repeat(32))
            .execute(&pool)
            .await
            .unwrap();
        }
    }
    // A location's image says nothing about the item with the same ID.
    sqlx::query(
        "INSERT INTO attachments (entity_type, entity_id, filename, mime_type, sha256, size_bytes) \
         VALUES ('location', 3, 'a', 'image/png', ?, 0)",
    )
    .bind("0a".repeat(32))
    .execute(&pool)
    .await
    .unwrap();

    db::migrate(&pool).await.unwrap();

    let kept: Vec<String> =
        sqlx::query_scalar("SELECT name FROM items WHERE picture = 'saw' ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(kept, ["manual", "bare"]);
}
