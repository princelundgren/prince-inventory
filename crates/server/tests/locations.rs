mod common;

use common::{define, service};
use prince_inventory_core::{
    DeleteMode, EntityType, FieldType, ItemDraft, ItemId, ItemPatch, LocationDraft, LocationId,
    PageRequest,
};
use prince_inventory_server::service::{Entity, Service, ServiceError};
use serde_json::json;

async fn add(service: &Service, name: &str, parent: Option<LocationId>) -> LocationId {
    let mut draft = LocationDraft::new(name);
    draft.parent_id = parent;
    service.create_location(&draft).await.unwrap().id
}

async fn put(service: &Service, location: LocationId) -> ItemId {
    let mut draft = ItemDraft::new("thing");
    draft.location_id = Some(location);
    service.create_item(&draft).await.unwrap().id
}

async fn parent_of(service: &Service, id: LocationId) -> Option<LocationId> {
    service.get_location(id).await.unwrap().parent_id
}

async fn location_of(service: &Service, id: ItemId) -> Option<LocationId> {
    service.get_item(id).await.unwrap().location_id
}

#[tokio::test]
async fn location_create_read_update_delete() {
    let (service, _dir) = service().await;
    let house = add(&service, "House", None).await;
    let id = add(&service, "Shed", None).await;
    let mut draft = LocationDraft::new(" Garage ");
    draft.parent_id = Some(house);
    draft.description = "cold".to_owned();

    let updated = service.update_location(id, &draft).await.unwrap();

    assert_eq!(updated.name, "Garage");
    assert_eq!(updated.parent_id, Some(house));
    assert_eq!(updated.description, "cold");
    assert_eq!(service.get_location(id).await.unwrap(), updated);
    assert_eq!(
        service
            .list_locations(PageRequest::default())
            .await
            .unwrap()
            .items
            .len(),
        2
    );
    service
        .delete_location(id, DeleteMode::RefuseIfNotEmpty)
        .await
        .unwrap();
    assert!(matches!(
        service.get_location(id).await,
        Err(ServiceError::NotFound {
            entity: Entity::Location,
            ..
        })
    ));
}

#[tokio::test]
async fn location_field_values_are_stored_and_replaced() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Location, "room", FieldType::Text).await;
    let mut draft = LocationDraft::new("Shelf");

    draft.extra = json!({"room": "attic"}).as_object().unwrap().clone();
    let created = service.create_location(&draft).await.unwrap();
    assert_eq!(created.extra, draft.extra);
    assert_eq!(service.get_location(created.id).await.unwrap(), created);

    draft.extra = json!({"room": "cellar"}).as_object().unwrap().clone();
    let updated = service.update_location(created.id, &draft).await.unwrap();
    assert_eq!(updated.extra, draft.extra);
    assert_eq!(service.get_location(created.id).await.unwrap(), updated);
}

#[tokio::test]
async fn location_operations_report_missing_records() {
    let (service, _dir) = service().await;
    let existing = add(&service, "existing", None).await;
    let missing = LocationId(99);
    let draft = LocationDraft::new("x");
    let mut orphan = draft.clone();
    orphan.parent_id = Some(missing);

    for result in [
        service.update_location(missing, &draft).await.map(drop),
        service.update_location(existing, &orphan).await.map(drop),
        service
            .delete_location(missing, DeleteMode::RefuseIfNotEmpty)
            .await,
        service
            .delete_location(existing, DeleteMode::ReassignTo(missing))
            .await,
    ] {
        assert!(matches!(
            result,
            Err(ServiceError::NotFound {
                entity: Entity::Location,
                id: 99
            })
        ));
    }
}

#[tokio::test]
async fn moves_that_create_a_cycle_are_refused() {
    let (service, _dir) = service().await;
    let top = add(&service, "top", None).await;
    let middle = add(&service, "middle", Some(top)).await;
    let bottom = add(&service, "bottom", Some(middle)).await;

    for (location, parent) in [(top, top), (top, middle), (top, bottom)] {
        let mut draft = LocationDraft::new("moved");
        draft.parent_id = Some(parent);
        assert!(matches!(
            service.update_location(location, &draft).await,
            Err(ServiceError::Cycle { .. })
        ));
    }
    assert_eq!(parent_of(&service, top).await, None);
    assert_eq!(service.get_location(top).await.unwrap().name, "top");
}

#[tokio::test]
async fn a_location_cannot_be_created_as_its_own_parent() {
    let (service, _dir) = service().await;
    let first = add(&service, "first", None).await;
    let mut draft = LocationDraft::new("loop");
    draft.parent_id = Some(LocationId(first.0 + 1));

    assert!(matches!(
        service.create_location(&draft).await,
        Err(ServiceError::NotFound { .. })
    ));
    assert_eq!(
        service
            .list_locations(PageRequest::default())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
}

#[tokio::test]
async fn deleting_a_non_empty_location_reports_direct_contents() {
    let (service, _dir) = service().await;
    let shelf = add(&service, "shelf", None).await;
    let boxed = add(&service, "box", Some(shelf)).await;
    add(&service, "tin", Some(boxed)).await;
    put(&service, shelf).await;
    let archived = put(&service, shelf).await;
    put(&service, boxed).await;
    let archive = ItemPatch {
        archived: Some(true),
        ..ItemPatch::default()
    };
    service.patch_item(archived, &archive).await.unwrap();

    let refused = service
        .delete_location(shelf, DeleteMode::RefuseIfNotEmpty)
        .await;

    assert!(matches!(
        refused,
        Err(ServiceError::NotEmpty {
            items: 2,
            children: 1
        })
    ));
    assert_eq!(location_of(&service, archived).await, Some(shelf));
}

#[tokio::test]
async fn reassigning_moves_items_and_direct_children() {
    let (service, _dir) = service().await;
    let old = add(&service, "old", None).await;
    let child = add(&service, "child", Some(old)).await;
    let grandchild = add(&service, "grandchild", Some(child)).await;
    let new = add(&service, "new", None).await;
    let item = put(&service, old).await;

    service
        .delete_location(old, DeleteMode::ReassignTo(new))
        .await
        .unwrap();

    assert_eq!(location_of(&service, item).await, Some(new));
    assert_eq!(parent_of(&service, child).await, Some(new));
    assert_eq!(parent_of(&service, grandchild).await, Some(child));
    assert_eq!(
        service
            .list_locations(PageRequest::default())
            .await
            .unwrap()
            .items
            .len(),
        3
    );
}

#[tokio::test]
async fn reassigning_into_the_deleted_subtree_changes_nothing() {
    let (service, _dir) = service().await;
    let old = add(&service, "old", None).await;
    let child = add(&service, "child", Some(old)).await;
    let grandchild = add(&service, "grandchild", Some(child)).await;
    let item = put(&service, old).await;

    for target in [old, child, grandchild] {
        assert!(matches!(
            service
                .delete_location(old, DeleteMode::ReassignTo(target))
                .await,
            Err(ServiceError::Cycle { .. })
        ));
    }
    assert!(matches!(
        service
            .delete_location(old, DeleteMode::ReassignTo(LocationId(99)))
            .await,
        Err(ServiceError::NotFound { id: 99, .. })
    ));
    assert_eq!(location_of(&service, item).await, Some(old));
    assert_eq!(parent_of(&service, child).await, Some(old));
}

#[tokio::test]
async fn unlinking_unassigns_items_and_lifts_children() {
    let (service, _dir) = service().await;
    let top = add(&service, "top", None).await;
    let middle = add(&service, "middle", Some(top)).await;
    let child = add(&service, "child", Some(middle)).await;
    let item = put(&service, middle).await;

    service
        .delete_location(middle, DeleteMode::Unlink)
        .await
        .unwrap();

    assert_eq!(location_of(&service, item).await, None);
    assert_eq!(parent_of(&service, child).await, Some(top));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn opposite_moves_at_once_never_create_a_cycle() {
    let (service, _dir) = service().await;

    for _ in 0..50 {
        let a = add(&service, "a", None).await;
        let b = add(&service, "b", None).await;
        let move_under = |location, parent| {
            let service = service.clone();
            let mut draft = LocationDraft::new("moved");
            draft.parent_id = Some(parent);
            tokio::spawn(async move { service.update_location(location, &draft).await })
        };
        let (first, second) = (move_under(a, b), move_under(b, a));

        let results = [first.await.unwrap(), second.await.unwrap()];

        assert!(
            matches!(
                results,
                [Ok(_), Err(ServiceError::Cycle { .. })] | [Err(ServiceError::Cycle { .. }), Ok(_)]
            ),
            "{results:?}"
        );
    }
}

#[tokio::test]
async fn either_items_or_children_alone_block_a_delete() {
    let (service, _dir) = service().await;
    let drawer = add(&service, "drawer", None).await;
    put(&service, drawer).await;
    let cabinet = add(&service, "cabinet", None).await;
    add(&service, "tray", Some(cabinet)).await;

    for (location, expected) in [(drawer, (1, 0)), (cabinet, (0, 1))] {
        match service
            .delete_location(location, DeleteMode::RefuseIfNotEmpty)
            .await
        {
            Err(ServiceError::NotEmpty { items, children }) => {
                assert_eq!((items, children), expected);
            }
            other => panic!("unexpected result: {other:?}"),
        }
    }
}
