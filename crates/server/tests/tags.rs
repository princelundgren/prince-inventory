mod common;

use common::service;
use prince_inventory_core::{ItemDraft, ItemId, PageRequest, TagId};
use prince_inventory_server::service::{Entity, ServiceError};

#[tokio::test]
async fn tags_are_unique_ignoring_case_beyond_ascii() {
    let (service, _dir) = service().await;
    let tag = service.create_tag(" Ärger ").await.unwrap();
    let other = service.create_tag("tools").await.unwrap();

    assert!(matches!(
        service.create_tag("äRGER").await,
        Err(ServiceError::Conflict(_))
    ));
    assert!(matches!(
        service.rename_tag(other.id, "ärger").await,
        Err(ServiceError::Conflict(_))
    ));
    let renamed = service.rename_tag(tag.id, "ärger").await.unwrap();
    assert_eq!(service.get_tag(tag.id).await.unwrap(), renamed);
}

#[tokio::test]
async fn tags_attach_to_items_and_disappear_with_the_tag() {
    let (service, _dir) = service().await;
    let item = service
        .create_item(&ItemDraft::new("saw"))
        .await
        .unwrap()
        .id;
    let wood = service.create_tag("Wood").await.unwrap();
    let hand = service.create_tag("hand").await.unwrap();

    service.add_item_tag(item, wood.id).await.unwrap();
    service.add_item_tag(item, wood.id).await.unwrap();
    service.add_item_tag(item, hand.id).await.unwrap();

    let by_name = [hand.clone(), wood.clone()];
    assert_eq!(service.item_tags(item).await.unwrap(), by_name);
    assert_eq!(
        service
            .list_tags(PageRequest::default())
            .await
            .unwrap()
            .items,
        by_name
    );
    service.remove_item_tag(item, hand.id).await.unwrap();
    service.remove_item_tag(item, hand.id).await.unwrap();
    assert_eq!(
        service.item_tags(item).await.unwrap(),
        std::slice::from_ref(&wood)
    );
    service.delete_tag(wood.id).await.unwrap();
    assert!(service.item_tags(item).await.unwrap().is_empty());
    assert_eq!(
        service
            .list_tags(PageRequest::default())
            .await
            .unwrap()
            .items,
        [hand]
    );
}

#[tokio::test]
async fn tag_operations_report_missing_records() {
    let (service, _dir) = service().await;
    let item = service
        .create_item(&ItemDraft::new("saw"))
        .await
        .unwrap()
        .id;
    let tag = service.create_tag("wood").await.unwrap().id;
    let missing = TagId(99);

    for result in [
        service.get_tag(missing).await.map(drop),
        service.rename_tag(missing, "x").await.map(drop),
        service.delete_tag(missing).await,
        service.add_item_tag(item, missing).await,
        service.remove_item_tag(item, missing).await,
    ] {
        assert!(matches!(
            result,
            Err(ServiceError::NotFound {
                entity: Entity::Tag,
                id: 99
            })
        ));
    }
    for result in [
        service.add_item_tag(ItemId(99), tag).await,
        service.remove_item_tag(ItemId(99), tag).await,
        service.item_tags(ItemId(99)).await.map(drop),
    ] {
        assert!(matches!(
            result,
            Err(ServiceError::NotFound {
                entity: Entity::Item,
                id: 99
            })
        ));
    }
}
