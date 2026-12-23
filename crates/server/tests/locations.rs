mod common;

use common::{define, service};
use prince_inventory_core::{
    DeleteMode, EntityType, FieldType, ItemDraft, ItemId, ItemPatch, LocationDraft, LocationId,
    LocationPatch, MAX_LOCATION_DEPTH, PageRequest, ValidationError,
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

fn move_to(parent: LocationId) -> LocationPatch {
    LocationPatch {
        name: Some("moved".to_owned()),
        parent_id: Some(Some(parent)),
        ..LocationPatch::default()
    }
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
    let change = LocationPatch {
        name: Some(" Garage ".to_owned()),
        parent_id: Some(Some(house)),
        description: Some("cold".to_owned()),
        ..LocationPatch::default()
    };

    let updated = service.patch_location(id, &change).await.unwrap();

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

    let change = LocationPatch {
        extra: Some(json!({"room": "cellar"}).as_object().unwrap().clone()),
        ..LocationPatch::default()
    };
    let updated = service.patch_location(created.id, &change).await.unwrap();
    assert_eq!(Some(&updated.extra), change.extra.as_ref());
    assert_eq!(service.get_location(created.id).await.unwrap(), updated);
}

#[tokio::test]
async fn location_operations_report_missing_records() {
    let (service, _dir) = service().await;
    let existing = add(&service, "existing", None).await;
    let missing = LocationId(99);
    let orphan = move_to(missing);

    for result in [
        service
            .patch_location(missing, &move_to(existing))
            .await
            .map(drop),
        service
            .patch_location(missing, &LocationPatch::default())
            .await
            .map(drop),
        service.patch_location(existing, &orphan).await.map(drop),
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
        assert!(matches!(
            service.patch_location(location, &move_to(parent)).await,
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
            let patch = move_to(parent);
            tokio::spawn(async move { service.patch_location(location, &patch).await })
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

#[tokio::test]
async fn an_empty_patch_leaves_the_location_untouched() {
    let (service, _dir) = service().await;
    let id = add(&service, "bin", None).await;
    let before = service.get_location(id).await.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));

    let patched = service.patch_location(id, &LocationPatch::default()).await;

    assert_eq!(patched.unwrap(), before);
    assert_eq!(service.get_location(id).await.unwrap(), before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_patches_of_different_members_both_land() {
    let (service, _dir) = service().await;

    // Many rounds, since one pair may well run one after the other.
    for _ in 0..30 {
        let id = add(&service, "shed", None).await;
        let rename = LocationPatch {
            name: Some("barn".to_owned()),
            ..LocationPatch::default()
        };
        let describe = LocationPatch {
            description: Some("red".to_owned()),
            ..LocationPatch::default()
        };
        let (first, second) = (service.clone(), service.clone());

        let (renamed, described) = tokio::join!(
            tokio::spawn(async move { first.patch_location(id, &rename).await }),
            tokio::spawn(async move { second.patch_location(id, &describe).await }),
        );

        renamed.unwrap().unwrap();
        described.unwrap().unwrap();
        let location = service.get_location(id).await.unwrap();
        assert_eq!(
            (location.name.as_str(), location.description.as_str()),
            ("barn", "red")
        );
    }
}

/// A straight line of `length` locations, outermost first.
async fn chain(service: &Service, length: usize) -> Vec<LocationId> {
    let mut ids = Vec::new();
    for _ in 0..length {
        ids.push(add(service, "level", ids.last().copied()).await);
    }
    ids
}

#[tokio::test]
async fn nesting_stops_at_the_depth_limit_however_it_is_reached() {
    let (service, _dir) = service().await;
    let deepest = chain(&service, MAX_LOCATION_DEPTH).await;
    let (bottom, above) = (
        deepest[MAX_LOCATION_DEPTH - 1],
        deepest[MAX_LOCATION_DEPTH - 2],
    );
    let pair = chain(&service, 2).await;
    let holder = add(&service, "holder", None).await;
    let held = add(&service, "held", Some(holder)).await;
    let mut draft = LocationDraft::new("too deep");
    draft.parent_id = Some(bottom);

    for result in [
        service.create_location(&draft).await.map(drop),
        service
            .patch_location(pair[0], &move_to(above))
            .await
            .map(drop),
        service
            .delete_location(holder, DeleteMode::ReassignTo(bottom))
            .await,
    ] {
        assert!(matches!(
            result,
            Err(ServiceError::Validation(ValidationError::LocationTooDeep))
        ));
    }
    assert_eq!(parent_of(&service, pair[0]).await, None);
    assert_eq!(parent_of(&service, held).await, Some(holder));
    let kept = service.list_locations(PageRequest::default()).await;
    assert_eq!(kept.unwrap().total, MAX_LOCATION_DEPTH as i64 + 4);
    service
        .patch_location(pair[1], &move_to(above))
        .await
        .unwrap();
}
