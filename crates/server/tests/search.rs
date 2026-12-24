mod common;

use common::{define, service};
use prince_inventory_core::{
    ArchivedFilter, EntityType, FieldDraft, FieldKey, FieldType, ItemDraft, ItemId, ItemPatch,
    PageRequest, ValidationError,
};
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, ServiceError};
use serde_json::json;

async fn found(service: &Service, query: &str) -> Vec<ItemId> {
    let items = service
        .search_items(
            query,
            &ArchivedFilter::Include.into(),
            PageRequest::default(),
        )
        .await
        .unwrap()
        .items;
    items.into_iter().map(|item| item.id).collect()
}

/// The fields `draft` fills in.
async fn define_draft_fields(service: &Service) {
    for (key, field_type) in [
        ("maker", FieldType::Text),
        ("watts", FieldType::Integer),
        ("weight", FieldType::Float),
        ("cordless", FieldType::Boolean),
        ("broken", FieldType::Boolean),
    ] {
        define(service, EntityType::Item, key, field_type).await;
    }
    let mut tips = FieldDraft::new("Tips", FieldType::Choice);
    tips.choices = vec!["chisel".to_owned(), "conical".to_owned()];
    tips.multi_choice = true;
    let key = FieldKey::parse("tips").unwrap();
    service
        .create_field(EntityType::Item, &key, &tips)
        .await
        .unwrap();
}

fn draft() -> ItemDraft {
    let mut draft = ItemDraft::new("Soldering iron");
    draft.description = "temperature controlled".to_owned();
    draft.extra = json!({
        "maker": "Hakko",
        "watts": 70,
        "weight": 2.25,
        "tips": ["chisel", "conical"],
        "cordless": true,
        "broken": false,
    })
    .as_object()
    .unwrap()
    .clone();
    draft
}

#[tokio::test]
async fn finds_items_by_name_description_and_field_values_but_not_keys() {
    let (service, _dir) = service().await;
    define_draft_fields(&service).await;
    let id = service.create_item(&draft()).await.unwrap().id;
    service
        .create_item(&ItemDraft::new("Hammer"))
        .await
        .unwrap();

    for query in [
        "soldering",
        "temperature",
        "hakko",
        "70",
        "2.25",
        "conical",
        "iron chis",
    ] {
        assert_eq!(found(&service, query).await, [id], "query {query:?}");
    }
    for query in [
        "maker",
        "tips",
        "cordless",
        "true",
        "false",
        "1",
        "0",
        "soldering hammer",
        "solde iron",
    ] {
        assert!(found(&service, query).await.is_empty(), "query {query:?}");
    }
}

#[tokio::test]
async fn follows_item_updates_and_deletes() {
    let (service, _dir) = service().await;
    define_draft_fields(&service).await;
    let id = service.create_item(&draft()).await.unwrap().id;

    let mut change = ItemPatch {
        name: Some("Heat gun".to_owned()),
        description: Some(String::new()),
        ..ItemPatch::default()
    };
    let removed = draft().extra.into_iter().map(|(key, _)| (key, json!(null)));
    change.extra = Some(removed.collect());
    service.patch_item(id, &change).await.unwrap();

    assert_eq!(found(&service, "heat").await, [id]);
    for stale in ["soldering", "temperature", "hakko"] {
        assert!(found(&service, stale).await.is_empty(), "query {stale:?}");
    }
    service.delete_item(id).await.unwrap();
    assert!(found(&service, "heat").await.is_empty());
}

#[tokio::test]
async fn follows_tag_assignment_rename_removal_and_deletion() {
    let (service, _dir) = service().await;
    define_draft_fields(&service).await;
    let id = service.create_item(&draft()).await.unwrap().id;
    let tag = service.create_tag("electronics").await.unwrap().id;
    let other = service.create_tag("bench").await.unwrap().id;

    service.add_item_tag(id, tag).await.unwrap();
    service.add_item_tag(id, other).await.unwrap();
    assert_eq!(found(&service, "electronics bench").await, [id]);

    service.rename_tag(tag, "workshop").await.unwrap();
    assert_eq!(found(&service, "workshop").await, [id]);
    assert!(found(&service, "electronics").await.is_empty());

    service.delete_tag(tag).await.unwrap();
    assert!(found(&service, "workshop").await.is_empty());
    assert_eq!(found(&service, "bench").await, [id]);

    service.remove_item_tag(id, other).await.unwrap();
    assert!(found(&service, "bench").await.is_empty());
    assert_eq!(found(&service, "soldering").await, [id]);
}

#[tokio::test]
async fn ranks_better_matches_first() {
    let (service, _dir) = service().await;
    let mut weak = ItemDraft::new("Stand");
    weak.description = "holds a drill while it is stored on the wall".to_owned();
    let weak = service.create_item(&weak).await.unwrap().id;
    let strong = service
        .create_item(&ItemDraft::new("Drill"))
        .await
        .unwrap()
        .id;

    assert_eq!(found(&service, "drill").await, [strong, weak]);
}

#[tokio::test]
async fn search_input_is_never_query_syntax() {
    let (service, _dir) = service().await;
    let mut item = ItemDraft::new("USB-C cable");
    item.description = "black AND white".to_owned();
    let id = service.create_item(&item).await.unwrap().id;

    for query in ["usb-c", "\"usb", "cab*", "AND", "black AND whi", "(usb)"] {
        assert_eq!(found(&service, query).await, [id], "query {query:?}");
    }
    for query in [
        "",
        "   ",
        "\"",
        "*",
        "-",
        "\"\"\"",
        "ⓐ",
        "usb\0\"",
        "name:usb",
        "usb OR nothing",
        "NEAR(usb cable)",
        "^usb -cable",
    ] {
        service
            .search_items(
                query,
                &ArchivedFilter::Include.into(),
                PageRequest::default(),
            )
            .await
            .unwrap_or_else(|err| panic!("query {query:?}: {err:?}"));
    }
    assert!(found(&service, "usb OR nothing").await.is_empty());
    assert!(found(&service, "name:usb").await.is_empty());
}

#[tokio::test]
async fn deleting_tagged_and_untagged_items_removes_their_index_rows() {
    let dir = tempfile::tempdir().unwrap();
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    db::migrate(&pool).await.unwrap();
    let service = Service::open(pool.clone(), dir.path()).unwrap();
    define_draft_fields(&service).await;
    let id = service.create_item(&draft()).await.unwrap().id;
    let tag = service.create_tag("bench").await.unwrap().id;
    service.add_item_tag(id, tag).await.unwrap();
    let untagged = service.create_item(&draft()).await.unwrap().id;

    service.delete_item(id).await.unwrap();
    service.delete_item(untagged).await.unwrap();

    // Searched directly: `search_items` joins `items`, which would hide leftover rows.
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM item_search")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn refuses_queries_over_the_length_limit() {
    let (service, _dir) = service().await;
    let id = service.create_item(&ItemDraft::new("é")).await.unwrap().id;
    let longest = "é ".repeat(50);

    assert_eq!(found(&service, &longest).await, [id]);
    assert!(matches!(
        service
            .search_items(
                &format!("{longest}é"),
                &ArchivedFilter::Include.into(),
                PageRequest::default()
            )
            .await,
        Err(ServiceError::Validation(
            ValidationError::SearchQueryTooLong { .. }
        ))
    ));
}

#[tokio::test]
async fn follows_a_change_to_any_one_indexed_column() {
    let (service, _dir) = service().await;
    define_draft_fields(&service).await;
    let id = service.create_item(&draft()).await.unwrap().id;

    let patch = |change| serde_json::from_value::<ItemPatch>(change).unwrap();

    for (change, word) in [
        (json!({"name": "Hot tweezers"}), "tweezers"),
        (json!({"description": "spare"}), "spare"),
        (json!({"extra": {"maker": "Weller"}}), "weller"),
    ] {
        service.patch_item(id, &patch(change)).await.unwrap();
        assert_eq!(found(&service, word).await, [id]);
    }
}

#[tokio::test]
async fn finds_archived_items_and_ignores_accents() {
    let (service, _dir) = service().await;
    let mut item = ItemDraft::new("Café grinder");
    item.archived = true;
    let id = service.create_item(&item).await.unwrap().id;

    assert_eq!(found(&service, "cafe").await, [id]);
}
