mod common;

use common::service;
use prince_inventory_core::{
    EntityType, FieldDraft, FieldKey, FieldType, MAX_FIELDS_PER_ENTITY, ValidationError,
};
use prince_inventory_server::service::{Service, ServiceError};
use serde_json::json;

fn key(raw: &str) -> FieldKey {
    FieldKey::parse(raw).unwrap()
}

async fn keys(service: &Service, entity: EntityType) -> Vec<String> {
    let fields = service.list_fields(entity).await.unwrap();
    fields.into_iter().map(|field| field.key.into()).collect()
}

#[tokio::test]
async fn a_field_is_stored_as_validated() {
    let (service, _dir) = service().await;
    let mut radio = FieldDraft::new(" Radio ", FieldType::Choice);
    radio.choices = vec![" Wi-Fi ".to_owned(), "LoRa".to_owned()];
    radio.multi_choice = true;
    radio.default_value = Some(json!(["LoRa"]));
    radio.sort_order = -3;
    let mut memory = FieldDraft::new("Memory", FieldType::Float);
    memory.unit = Some("GB".to_owned());

    let created = service
        .create_field(EntityType::Item, &key("radio"), &radio)
        .await
        .unwrap();
    let plain = service
        .create_field(EntityType::Location, &key("memory"), &memory)
        .await
        .unwrap();

    assert_eq!(created.entity_type, EntityType::Item);
    assert_eq!(created.field, radio.validate().unwrap());
    assert_eq!(plain.entity_type, EntityType::Location);
    assert_eq!(plain.field, memory);
    let read = service.get_field(EntityType::Item, &key("radio")).await;
    assert_eq!(read.unwrap(), created);
}

#[tokio::test]
async fn fields_are_listed_per_entity_by_sort_order_then_key() {
    let (service, _dir) = service().await;
    for (name, sort_order) in [("b", 1), ("c", 0), ("a", 1)] {
        let mut draft = FieldDraft::new(name, FieldType::Text);
        draft.sort_order = sort_order;
        service
            .create_field(EntityType::Item, &key(name), &draft)
            .await
            .unwrap();
    }

    assert_eq!(keys(&service, EntityType::Item).await, ["c", "a", "b"]);
    assert!(keys(&service, EntityType::Location).await.is_empty());
}

#[tokio::test]
async fn taken_keys_invalid_drafts_and_missing_fields_are_reported() {
    let (service, _dir) = service().await;
    let text = FieldDraft::new("Maker", FieldType::Text);
    service
        .create_field(EntityType::Item, &key("maker"), &text)
        .await
        .unwrap();

    let taken = service
        .create_field(EntityType::Item, &key("maker"), &text)
        .await;
    let invalid = service
        .create_field(
            EntityType::Item,
            &key("radio"),
            &FieldDraft::new("Radio", FieldType::Choice),
        )
        .await;
    let missing = service.get_field(EntityType::Location, &key("maker")).await;

    assert!(matches!(taken, Err(ServiceError::Conflict(_))));
    assert!(matches!(
        invalid,
        Err(ServiceError::Validation(
            ValidationError::ChoiceCount { .. }
        ))
    ));
    assert!(matches!(
        missing,
        Err(ServiceError::FieldNotFound {
            entity: EntityType::Location,
            key: missing
        }) if missing == key("maker")
    ));
    assert_eq!(keys(&service, EntityType::Item).await, ["maker"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_creates_never_exceed_the_field_limit() {
    let (service, _dir) = service().await;
    let draft = FieldDraft::new("f", FieldType::Text);
    for n in 0..MAX_FIELDS_PER_ENTITY - 1 {
        service
            .create_field(EntityType::Item, &key(&format!("f{n}")), &draft)
            .await
            .unwrap();
    }

    let tasks: Vec<_> = (0..8)
        .map(|n| {
            let (service, draft) = (service.clone(), draft.clone());
            tokio::spawn(async move {
                let key = key(&format!("last{n}"));
                service.create_field(EntityType::Item, &key, &draft).await
            })
        })
        .collect();
    let mut created = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(_) => created += 1,
            Err(ServiceError::Validation(ValidationError::TooManyFields)) => {}
            Err(err) => panic!("unexpected error: {err:?}"),
        }
    }

    assert_eq!(created, 1);
    assert_eq!(
        keys(&service, EntityType::Item).await.len(),
        MAX_FIELDS_PER_ENTITY
    );
    service
        .create_field(EntityType::Location, &key("f0"), &draft)
        .await
        .unwrap();
}
