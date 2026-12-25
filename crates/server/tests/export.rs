mod common;

use std::fs;

use common::{define, service};
use prince_inventory_core::{
    AttachmentTarget, EntityType, FieldType, ItemDraft, LocationDraft, LocationPatch, PageRequest,
};
use prince_inventory_server::db;
use prince_inventory_server::service::{Export, Service, ServiceError};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tempfile::TempDir;
use tokio::io::AsyncReadExt;

/// A second way into the database, for what the service would not write.
async fn database(dir: &TempDir) -> SqlitePool {
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    db::connect_sqlite(&url).await.unwrap()
}

fn temporary_files(dir: &TempDir) -> usize {
    fs::read_dir(dir.path().join("attachments"))
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            let name = name.to_string_lossy();
            // What the sweep at startup removes.
            name.starts_with(".upload-") && name.ends_with(".tmp")
        })
        .count()
}

/// Two fields, a location inside a later one, two tags, an item before a deleted one, and the
/// same file on the item and a location.
async fn inventory() -> (Service, TempDir) {
    let (service, dir) = service().await;
    define(&service, EntityType::Item, "serial", FieldType::Text).await;
    define(&service, EntityType::Location, "serial", FieldType::Integer).await;
    let shelf = service
        .create_location(&LocationDraft::new("Shelf"))
        .await
        .unwrap();
    let garage = service
        .create_location(&LocationDraft::new("Garage"))
        .await
        .unwrap();
    let inside = LocationPatch {
        parent_id: Some(Some(garage.id)),
        extra: Some([("serial".to_owned(), json!(7))].into_iter().collect()),
        ..LocationPatch::default()
    };
    service.patch_location(shelf.id, &inside).await.unwrap();
    let mut drill = ItemDraft::new("drill");
    drill.location_id = Some(shelf.id);
    drill.extra.insert("serial".to_owned(), json!("A-1"));
    let drill = service.create_item(&drill).await.unwrap();
    let gone = service.create_item(&ItemDraft::new("gone")).await.unwrap();
    service.delete_item(gone.id).await.unwrap();
    for name in ["power", "Åsa's"] {
        let tag = service.create_tag(name).await.unwrap();
        service.add_item_tag(drill.id, tag.id).await.unwrap();
    }
    for (target, content) in [
        (AttachmentTarget::Item(drill.id), "manual"),
        (AttachmentTarget::Location(garage.id), "manual"),
    ] {
        service
            .attach(target, "a.txt", "text/plain", content.into())
            .await
            .unwrap();
    }
    (service, dir)
}

async fn read(mut export: Export) -> Vec<u8> {
    let mut content = Vec::new();
    export.read_to_end(&mut content).await.unwrap();
    assert_eq!(content.len() as u64, export.size_bytes());
    content
}

/// Every record of the inventory, as the service reads it, in the form of `inventory.json`.
async fn records(service: &Service) -> Value {
    let all = PageRequest::default();
    let mut fields = service.list_fields(EntityType::Item).await.unwrap();
    fields.extend(service.list_fields(EntityType::Location).await.unwrap());
    let locations = service.list_locations(all).await.unwrap().items;
    let mut tags = service.list_tags(all).await.unwrap().items;
    tags.sort_by_key(|tag| tag.id.0);
    let mut items = Vec::new();
    let mut attachments = Vec::new();
    for item in service
        .list_items(&Default::default(), all)
        .await
        .unwrap()
        .items
    {
        let mut tag_ids: Vec<i64> = service
            .item_tags(item.id)
            .await
            .unwrap()
            .iter()
            .map(|tag| tag.id.0)
            .collect();
        tag_ids.sort_unstable();
        let mut archived = json!(item);
        archived["tag_ids"] = json!(tag_ids);
        items.push(archived);
    }
    for id in 1..=2 {
        let id = prince_inventory_core::AttachmentId(id);
        attachments.push(service.get_attachment(id).await.unwrap());
    }
    json!({
        "format": "prince-inventory",
        "version": 1,
        "last_ids": {"item": 2, "location": 2, "tag": 2, "attachment": 2},
        "fields": fields,
        "locations": locations,
        "tags": tags,
        "items": items,
        "attachments": attachments,
    })
}

#[tokio::test]
async fn inventory_json_holds_every_record_in_its_order_and_leaves_no_file() {
    let (service, dir) = inventory().await;

    let export = service.export_inventory().await.unwrap();

    assert_eq!(temporary_files(&dir), 1);
    let content = String::from_utf8(read(export).await).unwrap();
    assert_eq!(temporary_files(&dir), 0);
    let document: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(document, records(&service).await);
    let members = [
        "format",
        "version",
        "last_ids",
        "fields",
        "locations",
        "tags",
        "items",
        "attachments",
    ];
    let places = members.map(|member| content.find(&format!("\"{member}\":")).unwrap());
    assert!(places.is_sorted(), "{places:?}");
}

#[tokio::test]
async fn an_empty_inventory_has_no_records_and_no_last_ids() {
    let (service, _dir) = service().await;

    let content = read(service.export_inventory().await.unwrap()).await;

    let document: Value = serde_json::from_slice(&content).unwrap();
    assert_eq!(
        document["last_ids"],
        json!({"item": 0, "location": 0, "tag": 0, "attachment": 0})
    );
    for kind in ["fields", "locations", "tags", "items", "attachments"] {
        assert_eq!(document[kind], json!([]), "{kind}");
    }
}

#[tokio::test]
async fn more_records_than_one_page_are_all_written_with_their_tags() {
    let (service, dir) = service().await;
    let tag = service.create_tag("spare").await.unwrap();
    let pool = database(&dir).await;
    sqlx::raw_sql(
        "WITH RECURSIVE n (id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM n WHERE id < 1201) \
         INSERT INTO items (name) SELECT 'screw ' || id FROM n; \
         INSERT INTO item_tags (item_id, tag_id) SELECT id, 1 FROM items WHERE id % 2 = 0; \
         DELETE FROM items WHERE id BETWEEN 400 AND 700;",
    )
    .execute(&pool)
    .await
    .unwrap();

    let content = read(service.export_inventory().await.unwrap()).await;

    let document: Value = serde_json::from_slice(&content).unwrap();
    let items = document["items"].as_array().unwrap();
    assert_eq!(items.len(), 900);
    for (item, id) in items.iter().zip((1..400).chain(701..)) {
        assert_eq!(item["id"], id);
        let tag_ids = if id % 2 == 0 { vec![tag.id] } else { vec![] };
        assert_eq!(item["tag_ids"], json!(tag_ids));
    }
}

#[tokio::test]
async fn a_record_a_restore_would_refuse_is_named() {
    for (damage, record) in [
        ("UPDATE items SET name = ' drill' WHERE id = 1", "item 1"),
        (
            "UPDATE attachments SET filename = 'a/b' WHERE id = 2",
            "attachment 2",
        ),
        (
            "UPDATE locations SET parent_id = 9 WHERE id = 1",
            "location 1",
        ),
        (
            "UPDATE extra_field_definitions SET default_value = 'x' WHERE entity_type = 'item'",
            "item field 'serial'",
        ),
        (
            "UPDATE extra_field_definitions SET key = CAST(X'ff' AS TEXT) WHERE entity_type = 'item'",
            "item field",
        ),
        (
            "UPDATE sqlite_sequence SET seq = 0 WHERE name = 'tags'",
            "tag 1",
        ),
        (
            "UPDATE sqlite_sequence SET seq = 'x' WHERE name = 'tags'",
            "last tag ID",
        ),
    ] {
        let (service, dir) = inventory().await;
        let pool = database(&dir).await;
        let damage = format!("PRAGMA foreign_keys = OFF; {damage}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(damage))
            .execute(&pool)
            .await
            .unwrap();

        let refused = service.export_inventory().await.unwrap_err();

        let ServiceError::DamagedData(error) = refused else {
            panic!("{record}: {refused}");
        };
        assert_eq!(error.record, record);
        assert_eq!(temporary_files(&dir), 0);
    }
}
