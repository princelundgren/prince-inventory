mod common;

use common::service;
use prince_inventory_core::{ItemDraft, ItemId, LocationId, Quantity, ValidationError};
use prince_inventory_server::service::{Entity, ServiceError};
use serde_json::json;

#[tokio::test]
async fn item_create_read_update_delete() {
    let (service, _dir) = service().await;
    let mut draft = ItemDraft::new("  Caliper  ");
    draft.extra = json!({"brand": "Acme"}).as_object().unwrap().clone();

    let created = service.create_item(&draft).await.unwrap();

    assert_eq!(created.name, "Caliper");
    assert_eq!(created.quantity, Quantity::ONE);
    assert_eq!(created.extra, draft.extra);
    assert!(created.created_at.ends_with('Z') && created.created_at.contains('T'));
    assert_eq!(service.get_item(created.id).await.unwrap(), created);

    draft.name = "Digital caliper".to_owned();
    draft.description = "digital".to_owned();
    draft.quantity = Quantity::new(3).unwrap();
    draft.extra = json!({"brand": "Mitutoyo"}).as_object().unwrap().clone();
    draft.archived = true;
    let updated = service.update_item(created.id, &draft).await.unwrap();

    assert_eq!(updated.name, "Digital caliper");
    assert_eq!(updated.created_at, created.created_at);
    assert_eq!(updated.description, "digital");
    assert_eq!(updated.quantity.get(), 3);
    assert_eq!(updated.extra, draft.extra);
    assert!(updated.archived);
    let second = service.create_item(&ItemDraft::new("Awl")).await.unwrap();
    assert_eq!(
        service.list_items().await.unwrap(),
        [updated, second.clone()]
    );

    service.delete_item(created.id).await.unwrap();
    assert_eq!(service.list_items().await.unwrap(), [second]);
}

#[tokio::test]
async fn item_ids_are_not_reused_after_delete() {
    let (service, _dir) = service().await;
    let first = service.create_item(&ItemDraft::new("a")).await.unwrap();
    service.delete_item(first.id).await.unwrap();

    let second = service.create_item(&ItemDraft::new("b")).await.unwrap();

    assert!(second.id.0 > first.id.0);
}

#[tokio::test]
async fn item_operations_report_missing_records_and_bad_names() {
    let (service, _dir) = service().await;
    let missing = ItemId(99);
    let draft = ItemDraft::new("a");
    let mut homeless = draft.clone();
    homeless.location_id = Some(LocationId(7));

    for result in [
        service.get_item(missing).await.map(drop),
        service.update_item(missing, &draft).await.map(drop),
        service.delete_item(missing).await,
    ] {
        assert!(matches!(
            result,
            Err(ServiceError::NotFound {
                entity: Entity::Item,
                id: 99
            })
        ));
    }
    assert!(matches!(
        service.create_item(&homeless).await,
        Err(ServiceError::NotFound {
            entity: Entity::Location,
            id: 7
        })
    ));
    assert!(matches!(
        service.create_item(&ItemDraft::new("  ")).await,
        Err(ServiceError::Validation(ValidationError::EmptyName))
    ));
    assert!(service.list_items().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_refused_update_changes_nothing() {
    let (service, _dir) = service().await;
    let item = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let mut homeless = ItemDraft::new("moved");
    homeless.location_id = Some(LocationId(7));

    assert!(matches!(
        service.update_item(item.id, &homeless).await,
        Err(ServiceError::NotFound {
            entity: Entity::Location,
            id: 7
        })
    ));
    assert!(matches!(
        service.update_item(item.id, &ItemDraft::new("  ")).await,
        Err(ServiceError::Validation(ValidationError::EmptyName))
    ));
    assert_eq!(service.get_item(item.id).await.unwrap(), item);
}
