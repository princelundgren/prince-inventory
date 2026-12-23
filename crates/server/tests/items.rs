mod common;

use common::{define, service};
use prince_inventory_core::{
    ArchivedFilter, EntityType, FieldType, ItemDraft, ItemId, LocationDraft, LocationId,
    MAX_DESCRIPTION_LEN, PageRequest, Quantity, ValidationError,
};
use prince_inventory_server::service::{Entity, ServiceError};
use serde_json::json;

#[tokio::test]
async fn item_create_read_update_delete() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "brand", FieldType::Text).await;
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
        service
            .list_items(ArchivedFilter::Include, PageRequest::default())
            .await
            .unwrap()
            .items,
        [updated, second.clone()]
    );

    service.delete_item(created.id).await.unwrap();
    assert_eq!(
        service
            .list_items(ArchivedFilter::Include, PageRequest::default())
            .await
            .unwrap()
            .items,
        [second]
    );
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
        service.adjust_quantity(missing, 1).await.map(drop),
        service.adjust_quantity(missing, 0).await.map(drop),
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
    assert!(
        service
            .list_items(ArchivedFilter::Include, PageRequest::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );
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

#[tokio::test]
async fn adjust_refuses_to_leave_the_valid_range() {
    let (service, _dir) = service().await;
    let id = service.create_item(&ItemDraft::new("m3")).await.unwrap().id;

    assert_eq!(
        service.adjust_quantity(id, 4).await.unwrap().quantity.get(),
        5
    );
    for delta in [-6, i64::MIN] {
        assert!(matches!(
            service.adjust_quantity(id, delta).await,
            Err(ServiceError::InsufficientQuantity { available: 5, .. })
        ));
    }
    assert!(matches!(
        service.adjust_quantity(id, i64::MAX - 4).await,
        Err(ServiceError::QuantityOverflow { available: 5, .. })
    ));
    assert_eq!(service.get_item(id).await.unwrap().quantity.get(), 5);
    assert_eq!(
        service
            .adjust_quantity(id, i64::MAX - 5)
            .await
            .unwrap()
            .quantity
            .get(),
        i64::MAX
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_adjusts_lose_no_updates_and_never_oversell() {
    let (service, _dir) = service().await;
    let id = service.create_item(&ItemDraft::new("m3")).await.unwrap().id;
    let adjust_many = |count: usize, delta: i64| {
        let tasks: Vec<_> = (0..count)
            .map(|_| {
                let service = service.clone();
                tokio::spawn(async move { service.adjust_quantity(id, delta).await })
            })
            .collect();
        async {
            let mut succeeded = 0;
            for task in tasks {
                match task.await.unwrap() {
                    Ok(_) => succeeded += 1,
                    Err(ServiceError::InsufficientQuantity { .. }) => {}
                    Err(err) => panic!("unexpected error: {err:?}"),
                }
            }
            succeeded
        }
    };

    assert_eq!(adjust_many(50, 1).await, 50);
    assert_eq!(service.get_item(id).await.unwrap().quantity.get(), 51);

    assert_eq!(adjust_many(80, -1).await, 51);
    assert_eq!(service.get_item(id).await.unwrap().quantity.get(), 0);
}

#[tokio::test]
async fn adjusting_by_zero_leaves_the_item_untouched() {
    let (service, _dir) = service().await;
    let item = service.create_item(&ItemDraft::new("m3")).await.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));

    assert_eq!(service.adjust_quantity(item.id, 0).await.unwrap(), item);
    assert_eq!(service.get_item(item.id).await.unwrap(), item);
}

#[tokio::test]
async fn descriptions_are_limited_on_items_and_locations() {
    let (service, _dir) = service().await;
    let longest = "é".repeat(MAX_DESCRIPTION_LEN);
    let mut item = ItemDraft::new("a");
    item.description = longest.clone();
    let mut location = LocationDraft::new("a");
    location.description = longest.clone();
    let item_id = service.create_item(&item).await.unwrap().id;
    let location_id = service.create_location(&location).await.unwrap().id;
    item.description.push('é');
    location.description.push('é');

    for result in [
        service.create_item(&item).await.map(drop),
        service.update_item(item_id, &item).await.map(drop),
        service.create_location(&location).await.map(drop),
        service
            .update_location(location_id, &location)
            .await
            .map(drop),
    ] {
        assert!(matches!(
            result,
            Err(ServiceError::Validation(
                ValidationError::DescriptionTooLong { .. }
            ))
        ));
    }
}
