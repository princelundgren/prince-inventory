mod common;

use common::service;
use prince_inventory_core::{LocationDraft, LocationId};
use prince_inventory_server::service::{Entity, Service, ServiceError};

async fn add(service: &Service, name: &str, parent: Option<LocationId>) -> LocationId {
    let mut draft = LocationDraft::new(name);
    draft.parent_id = parent;
    service.create_location(&draft).await.unwrap().id
}

async fn parent_of(service: &Service, id: LocationId) -> Option<LocationId> {
    service.get_location(id).await.unwrap().parent_id
}

#[tokio::test]
async fn location_create_read_update() {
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
    assert_eq!(service.list_locations().await.unwrap().len(), 2);
    assert!(matches!(
        service.get_location(LocationId(99)).await,
        Err(ServiceError::NotFound {
            entity: Entity::Location,
            ..
        })
    ));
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
    assert_eq!(service.list_locations().await.unwrap().len(), 1);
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
