mod common;

use std::collections::HashSet;

use common::archive::{database, read};
use common::{serve, service};
use prince_inventory_core::{Item, ItemDraft, ItemFilter, ItemId, LabelCode, PageRequest};
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, ServiceError, ServiceResult};
use serde_json::json;

async fn restore(service: &Service, archive: &[u8]) -> ServiceResult<()> {
    let mut incoming = service.receive_archive(1 << 20)?;
    incoming.write(archive).await?;
    service.restore_archive(incoming).await
}

async fn codes(service: &Service) -> Vec<LabelCode> {
    let filter = ItemFilter::default();
    let page = service.list_items(&filter, PageRequest::default());
    let items = page.await.unwrap().items;
    items.into_iter().map(|item| item.code.unwrap()).collect()
}

#[tokio::test]
async fn a_new_item_has_a_code_that_no_edit_changes() {
    let (base, service, _dir) = serve().await;
    let saw = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let awl = service.create_item(&ItemDraft::new("awl")).await.unwrap();
    let code = saw.code.clone().unwrap();
    assert_ne!(Some(&code), awl.code.as_ref());

    let url = format!("{base}/items/{}", saw.id.0);
    let http = common::http();
    let renamed = http
        .patch(&url)
        .json(&json!({"name": "handsaw"}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        renamed.json::<Item>().await.unwrap().code,
        Some(code.clone())
    );

    for refused in [
        http.post(format!("{base}/items"))
            .json(&json!({"name": "file", "code": "0000000000"})),
        http.patch(&url).json(&json!({"code": "0000000000"})),
    ] {
        common::problem(refused.send().await.unwrap(), 422, "validation").await;
    }
    assert_eq!(service.get_item(saw.id).await.unwrap().code, Some(code));
}

#[tokio::test]
async fn by_code_answers_the_item_in_any_case() {
    let (base, service, _dir) = serve().await;
    let saw = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let code = saw.code.as_ref().unwrap().as_str().to_ascii_uppercase();
    let http = common::http();
    let by_code = |code: &str| http.get(format!("{base}/items/by-code/{code}")).send();

    let found = by_code(&code).await.unwrap();

    assert_eq!(found.status(), 200);
    assert_eq!(found.json::<Item>().await.unwrap().id, saw.id);
    // Of the alphabet or not, and a well-formed one that no item has.
    for unknown in ["nope", "iiiiiiiiii", "0000000000"] {
        common::problem(by_code(unknown).await.unwrap(), 404, "not_found").await;
    }
}

#[tokio::test]
async fn upgrade_gives_every_item_a_code() {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    sqlx::migrate!().run_to(13, &pool).await.unwrap();
    sqlx::query(
        "INSERT INTO items (name, updated_at) VALUES \
         ('saw', '2026-01-31T13:45:00.000Z'), ('awl', '2026-01-31T13:45:00.000Z')",
    )
    .execute(&pool)
    .await
    .unwrap();

    db::migrate(&pool).await.unwrap();

    let stored: Vec<(String, String)> = sqlx::query_as("SELECT code, updated_at FROM items")
        .fetch_all(&pool)
        .await
        .unwrap();
    let distinct: HashSet<LabelCode> = stored
        .iter()
        .map(|(code, _)| LabelCode::parse(code).unwrap())
        .collect();
    assert_eq!(distinct.len(), 2);
    assert!(
        stored
            .iter()
            .all(|(_, updated_at)| updated_at == "2026-01-31T13:45:00.000Z")
    );
}

#[tokio::test]
async fn migrate_fills_codes_left_missing() {
    let (service, dir) = service().await;
    let saw = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let awl = service.create_item(&ItemDraft::new("awl")).await.unwrap();
    let pool = database(&dir).await;
    sqlx::query("UPDATE items SET code = NULL WHERE id = ?")
        .bind(saw.id.0)
        .execute(&pool)
        .await
        .unwrap();

    db::migrate(&pool).await.unwrap();

    assert!(service.get_item(saw.id).await.unwrap().code.is_some());
    assert_eq!(service.get_item(awl.id).await.unwrap().code, awl.code);
}

#[tokio::test]
async fn restoring_a_version_1_archive_twice_succeeds() {
    let archive = include_bytes!("archives/v0.1.0.tar.gz");
    let (service, _dir) = service().await;

    restore(&service, archive).await.unwrap();
    let first = codes(&service).await;
    restore(&service, archive).await.unwrap();

    assert!(!first.is_empty());
    assert_eq!(codes(&service).await, first);
}

#[tokio::test]
async fn a_version_6_archive_with_other_codes_is_refused() {
    let (service, dir) = service().await;
    service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let archive = read(service.export_archive().await.unwrap()).await;
    restore(&service, &archive).await.unwrap();
    sqlx::query("UPDATE items SET code = '0000000000'")
        .execute(&database(&dir).await)
        .await
        .unwrap();

    let refused = restore(&service, &archive).await.unwrap_err();

    assert!(
        matches!(refused, ServiceError::InventoryNotEmpty),
        "{refused}"
    );
    let item = service.get_item(ItemId(1)).await.unwrap();
    assert_eq!(item.code.unwrap().as_str(), "0000000000");
}
