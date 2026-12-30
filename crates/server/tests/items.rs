mod common;

use common::{define, service};
use prince_inventory_core::{
    ArchivedFilter, AttachmentId, AttachmentTarget, EntityType, FieldType, ItemDraft, ItemId,
    ItemPatch, LocationDraft, LocationId, LocationPatch, MAX_DESCRIPTION_LEN, PageRequest,
    Quantity, TagId, ValidationError,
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

    let change = ItemPatch {
        name: Some("Digital caliper".to_owned()),
        description: Some("digital".to_owned()),
        quantity: Some(Quantity::new(3).unwrap()),
        extra: Some(json!({"brand": "Mitutoyo"}).as_object().unwrap().clone()),
        archived: Some(true),
        ..ItemPatch::default()
    };
    let updated = service.patch_item(created.id, &change).await.unwrap();

    assert_eq!(updated.name, "Digital caliper");
    assert_eq!(updated.created_at, created.created_at);
    assert_eq!(updated.description, "digital");
    assert_eq!(updated.quantity.get(), 3);
    assert_eq!(Some(&updated.extra), change.extra.as_ref());
    assert!(updated.archived);
    let second = service.create_item(&ItemDraft::new("Awl")).await.unwrap();
    assert_eq!(
        service
            .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
            .await
            .unwrap()
            .items,
        [second.clone(), updated]
    );

    service.delete_item(created.id).await.unwrap();
    assert_eq!(
        service
            .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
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
        service.patch_item(missing, &rename("a")).await.map(drop),
        service
            .patch_item(missing, &ItemPatch::default())
            .await
            .map(drop),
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
            .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

fn rename(name: &str) -> ItemPatch {
    ItemPatch {
        name: Some(name.to_owned()),
        ..ItemPatch::default()
    }
}

#[tokio::test]
async fn a_refused_patch_changes_nothing() {
    let (service, _dir) = service().await;
    let item = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let mut homeless = rename("moved");
    homeless.location_id = Some(Some(LocationId(7)));

    assert!(matches!(
        service.patch_item(item.id, &homeless).await,
        Err(ServiceError::NotFound {
            entity: Entity::Location,
            id: 7
        })
    ));
    assert!(matches!(
        service.patch_item(item.id, &rename("  ")).await,
        Err(ServiceError::Validation(ValidationError::EmptyName))
    ));
    assert_eq!(service.get_item(item.id).await.unwrap(), item);
}

#[tokio::test]
async fn an_empty_patch_leaves_the_item_untouched() {
    let (service, _dir) = service().await;
    let item = service.create_item(&ItemDraft::new("m3")).await.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));

    let patched = service.patch_item(item.id, &ItemPatch::default()).await;

    assert_eq!(patched.unwrap(), item);
    assert_eq!(service.get_item(item.id).await.unwrap(), item);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn patches_never_undo_concurrent_adjustments() {
    let (service, _dir) = service().await;
    let id = service.create_item(&ItemDraft::new("m3")).await.unwrap().id;
    let tasks: Vec<_> = (0..50)
        .map(|n| {
            let service = service.clone();
            tokio::spawn(async move {
                let patch = rename(&format!("m3 {n}"));
                let (patched, adjusted) = tokio::join!(
                    service.patch_item(id, &patch),
                    service.adjust_quantity(id, 1)
                );
                patched.unwrap();
                adjusted.unwrap();
            })
        })
        .collect();

    for task in tasks {
        task.await.unwrap();
    }

    assert_eq!(service.get_item(id).await.unwrap().quantity.get(), 51);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_patches_of_different_members_both_land() {
    let (service, _dir) = service().await;

    // Many rounds, since one pair may well run one after the other.
    for _ in 0..30 {
        let id = service
            .create_item(&ItemDraft::new("saw"))
            .await
            .unwrap()
            .id;
        let describe = ItemPatch {
            description: Some("rusty".to_owned()),
            ..ItemPatch::default()
        };
        let (first, second) = (service.clone(), service.clone());

        let (renamed, described) = tokio::join!(
            tokio::spawn(async move { first.patch_item(id, &rename("awl")).await }),
            tokio::spawn(async move { second.patch_item(id, &describe).await }),
        );

        renamed.unwrap().unwrap();
        described.unwrap().unwrap();
        let item = service.get_item(id).await.unwrap();
        assert_eq!(
            (item.name.as_str(), item.description.as_str()),
            ("awl", "rusty")
        );
    }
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
        service
            .patch_item(
                item_id,
                &ItemPatch {
                    description: Some(item.description.clone()),
                    ..ItemPatch::default()
                },
            )
            .await
            .map(drop),
        service.create_location(&location).await.map(drop),
        service
            .patch_location(
                location_id,
                &LocationPatch {
                    description: Some(location.description.clone()),
                    ..LocationPatch::default()
                },
            )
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

#[tokio::test]
async fn extra_is_limited_in_size_as_a_whole() {
    let (service, dir) = service().await;
    for n in 0..17 {
        for entity in [EntityType::Item, EntityType::Location] {
            define(&service, entity, &format!("f{n}"), FieldType::Text).await;
        }
    }
    let text = |keys: std::ops::Range<usize>| {
        let value = serde_json::Value::from("a".repeat(4000));
        keys.map(|n| (format!("f{n}"), value.clone()))
            .collect::<serde_json::Map<_, _>>()
    };
    let mut draft = ItemDraft::new("saw");
    draft.extra = text(0..17);
    let created = service.create_item(&draft).await.map(drop);
    draft.extra = text(0..16);
    let id = service.create_item(&draft).await.unwrap().id;
    let mut place = LocationDraft::new("bin");
    place.extra = text(0..17);
    let created_place = service.create_location(&place).await.map(drop);
    place.extra = text(0..16);
    let place_id = service.create_location(&place).await.unwrap().id;
    // One more key, small enough on its own, takes the stored `extra` over the limit.
    let grow = ItemPatch {
        extra: Some(text(16..17)),
        ..ItemPatch::default()
    };
    let grow_place = LocationPatch {
        extra: Some(text(16..17)),
        ..LocationPatch::default()
    };

    let grown = service.patch_item(id, &grow).await.map(drop);
    let grown_place = service.patch_location(place_id, &grow_place).await;

    for refused in [created, created_place, grown, grown_place.map(drop)] {
        assert!(matches!(
            refused,
            Err(ServiceError::Validation(
                ValidationError::ExtraTooLarge { .. }
            ))
        ));
    }
    // A record that is over the limit already, as no write through the service leaves one.
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = prince_inventory_server::db::connect_sqlite(&url)
        .await
        .unwrap();
    sqlx::query("UPDATE items SET extra = ? WHERE id = ?")
        .bind(serde_json::to_string(&text(0..17)).unwrap())
        .bind(id.0)
        .execute(&pool)
        .await
        .unwrap();
    let renamed = service.patch_item(id, &rename("awl")).await.unwrap();
    assert_eq!(renamed.name, "awl");
}

#[tokio::test]
async fn items_can_be_created_and_patched_with_tags_atomically() {
    let (service, _dir) = service().await;
    let tools = service.create_tag("tools").await.unwrap();
    let spare = service.create_tag("spare").await.unwrap();
    let cordless = service.create_tag("cordless").await.unwrap();

    // Unknown tag on create rolls back the entire item insert.
    let mut bad_draft = ItemDraft::new("ghost");
    bad_draft.tag_ids = vec![tools.id, TagId(999)];
    assert!(matches!(
        service.create_item(&bad_draft).await,
        Err(ServiceError::NotFound {
            entity: Entity::Tag,
            id: 999
        })
    ));
    assert!(
        service
            .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );

    // Create with duplicate tag IDs deduplicates and indexes tags for search.
    let mut draft = ItemDraft::new("drill");
    draft.tag_ids = vec![tools.id, spare.id, tools.id];
    let created = service.create_item(&draft).await.unwrap();
    assert_eq!(
        service.item_tags(created.id).await.unwrap(),
        vec![spare.clone(), tools.clone()]
    );
    let found = service
        .search_items(
            "spare",
            &ArchivedFilter::Exclude.into(),
            PageRequest::default(),
        )
        .await
        .unwrap();
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.items[0].id, created.id);

    // Patch omitting tag_ids leaves tags untouched.
    let renamed = service
        .patch_item(created.id, &rename("driver"))
        .await
        .unwrap();
    assert_eq!(
        service.item_tags(created.id).await.unwrap(),
        vec![spare.clone(), tools.clone()]
    );

    // Patch with unknown tag rolls back both field and tag changes.
    let mut bad_patch = rename("rolled back");
    bad_patch.tag_ids = Some(vec![cordless.id, TagId(888)]);
    assert!(matches!(
        service.patch_item(created.id, &bad_patch).await,
        Err(ServiceError::NotFound {
            entity: Entity::Tag,
            id: 888
        })
    ));
    assert_eq!(service.get_item(created.id).await.unwrap(), renamed);
    assert_eq!(
        service.item_tags(created.id).await.unwrap(),
        vec![spare.clone(), tools.clone()]
    );

    // Patch with only tag_ids updates updated_at, replaces tags atomically, and updates search.
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    let retagged = service
        .patch_item(
            created.id,
            &ItemPatch {
                tag_ids: Some(vec![cordless.id, tools.id, cordless.id]),
                ..ItemPatch::default()
            },
        )
        .await
        .unwrap();
    assert_ne!(retagged.updated_at, renamed.updated_at);
    assert_eq!(
        service.item_tags(created.id).await.unwrap(),
        vec![cordless.clone(), tools.clone()]
    );
    assert!(
        service
            .search_items(
                "spare",
                &ArchivedFilter::Exclude.into(),
                PageRequest::default()
            )
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        service
            .search_items(
                "cordless",
                &ArchivedFilter::Exclude.into(),
                PageRequest::default()
            )
            .await
            .unwrap()
            .items
            .len(),
        1
    );

    // Patch with empty tag_ids clears all tags.
    service
        .patch_item(
            created.id,
            &ItemPatch {
                tag_ids: Some(Vec::new()),
                ..ItemPatch::default()
            },
        )
        .await
        .unwrap();
    assert!(service.item_tags(created.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn pictures_come_in_the_chosen_order_and_new_ones_last() {
    let (service, _dir) = service().await;
    let saw = service
        .create_item(&ItemDraft::new("saw"))
        .await
        .unwrap()
        .id;
    let attach = async |name: &str, mime: &str| {
        let target = AttachmentTarget::Item(saw);
        let attached = service.attach(target, name, mime, name.into());
        attached.await.unwrap().id
    };
    let first = attach("first.png", "image/png").await;
    attach("manual.pdf", "application/pdf").await;
    let second = attach("second.png", "IMAGE/PNG; x=1").await;
    let third = attach("third.png", "image/png").await;
    let order = async |ids: &[AttachmentId]| {
        let patch = ItemPatch {
            picture_attachment_ids: Some(ids.to_vec()),
            ..ItemPatch::default()
        };
        service.patch_item(saw, &patch).await.unwrap().image_ids
    };
    let shown = async || service.get_item(saw).await.unwrap();

    assert_eq!(shown().await.image_ids, [first, second, third]);
    assert_eq!(order(&[third, first]).await, [third, first, second]);
    assert_eq!(shown().await.primary_image_id, Some(third));
    // Naming fewer than before takes the rest out of the order.
    assert_eq!(order(&[second]).await, [second, first, third]);
    let fourth = attach("fourth.png", "image/png").await;
    assert_eq!(shown().await.image_ids, [second, first, third, fourth]);

    order(&[third, second]).await;
    service.delete_attachment(third).await.unwrap();
    assert_eq!(shown().await.image_ids, [second, first, fourth]);
    assert_eq!(shown().await.primary_image_id, Some(second));

    assert_eq!(order(&[]).await, [first, second, fourth]);
    let listed = service
        .list_items(
            &prince_inventory_core::ItemFilter::default(),
            PageRequest::default(),
        )
        .await
        .unwrap();
    assert_eq!(listed.items[0].image_ids, [first, second, fourth]);
}

#[tokio::test]
async fn a_photo_wins_over_the_drawing_which_stays() {
    let (service, _dir) = service().await;
    let mut draft = ItemDraft::new("saw");
    draft.picture = serde_json::from_value(serde_json::json!("saw")).unwrap();
    let saw = service.create_item(&draft).await.unwrap();
    assert_eq!(saw.primary_image_id, None);
    let target = AttachmentTarget::Item(saw.id);
    let photo = service.attach(target, "a.png", "image/png", "png".into());
    let photo = photo.await.unwrap().id;

    let with_photo = service.get_item(saw.id).await.unwrap();
    assert_eq!(with_photo.primary_image_id, Some(photo));
    assert_eq!(with_photo.picture, saw.picture);

    let patch = serde_json::from_value(serde_json::json!({"picture": "awl"})).unwrap();
    let redrawn = service.patch_item(saw.id, &patch).await.unwrap();
    assert_eq!(redrawn.primary_image_id, Some(photo));

    service.delete_attachment(photo).await.unwrap();
    let without = service.get_item(saw.id).await.unwrap();
    assert_eq!(without.primary_image_id, None);
    assert_eq!(without.picture, redrawn.picture);
}

#[tokio::test]
async fn only_an_image_of_the_item_itself_can_be_its_picture() {
    let (service, _dir) = service().await;
    let saw = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let awl = service
        .create_item(&ItemDraft::new("awl"))
        .await
        .unwrap()
        .id;
    let shelf = LocationDraft::new("shelf");
    let shelf = service.create_location(&shelf).await.unwrap().id;
    let mut refused = vec![99];
    for (target, mime) in [
        (AttachmentTarget::Item(saw.id), "application/pdf"),
        (AttachmentTarget::Item(awl), "image/png"),
        (AttachmentTarget::Location(shelf), "image/png"),
    ] {
        let attached = service.attach(target, "a", mime, mime.into());
        refused.push(attached.await.unwrap().id.0);
    }

    for id in refused {
        let patch = ItemPatch {
            name: Some("renamed".to_owned()),
            picture_attachment_ids: Some(vec![AttachmentId(id)]),
            ..ItemPatch::default()
        };
        let error = service.patch_item(saw.id, &patch).await.unwrap_err();

        assert!(
            matches!(
                error,
                ServiceError::Validation(ValidationError::NotAnItemImage(refused)) if refused == id
            ),
            "{error}"
        );
    }
    assert_eq!(service.get_item(saw.id).await.unwrap().name, "saw");
}
