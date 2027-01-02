mod common;

use common::{define, service};
use prince_inventory_core::{
    ArchivedFilter, EntityType, FieldDeleteMode, FieldDraft, FieldFilter, FieldKey, FieldPreset,
    FieldType, FieldValueCount, ItemDraft, ItemFilter, ItemId, ItemPatch, LocationDraft,
    LocationFilter, LocationId, LocationPatch, MAX_FIELDS_PER_ENTITY, MAX_SEARCH_QUERY_LEN,
    PageRequest, ValidationError,
};
use prince_inventory_server::service::{Service, ServiceError};
use serde_json::{Map, Value, json};

fn key(raw: &str) -> FieldKey {
    FieldKey::parse(raw).unwrap()
}

fn extra(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

async fn create_with_default(service: &Service, entity: EntityType, name: &str, default: &str) {
    let mut draft = FieldDraft::new(name, FieldType::Text);
    draft.default_value = Some(json!(default));
    service
        .create_field(entity, &key(name), &draft)
        .await
        .unwrap();
}

async fn keys(service: &Service, entity: EntityType) -> Vec<String> {
    let fields = service.list_fields(entity).await.unwrap();
    fields.into_iter().map(|field| field.key.into()).collect()
}

#[tokio::test]
async fn a_date_field_defaulting_to_today_gives_new_records_the_utc_date() {
    let (service, _dir) = service().await;
    let mut draft = FieldDraft::new("Bought", FieldType::Date);
    draft.default_value = Some(json!("today"));
    for entity in [EntityType::Item, EntityType::Location] {
        let created = service
            .create_field(entity, &key("bought"), &draft)
            .await
            .unwrap();
        assert_eq!(created.field.default_value, Some(json!("today")));
    }
    let utc_today = || {
        let today = jiff::tz::Offset::UTC.to_datetime(jiff::Timestamp::now());
        json!(today.date().to_string())
    };

    let before = utc_today();
    let item = service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    let location = service
        .create_location(&LocationDraft::new("Garage"))
        .await
        .unwrap();
    let after = utc_today();

    for stored in [&item.extra["bought"], &location.extra["bought"]] {
        assert!(*stored == before || *stored == after, "{stored}");
    }
    let mut given = ItemDraft::new("Saw");
    given.extra = extra(json!({"bought": "2026-03-04"}));
    let given = service.create_item(&given).await.unwrap();
    assert_eq!(given.extra["bought"], json!("2026-03-04"));

    let mut literal = ItemDraft::new("Vice");
    literal.extra = extra(json!({"bought": "today"}));
    assert!(matches!(
        service.create_item(&literal).await,
        Err(ServiceError::Validation(
            ValidationError::InvalidFieldValue { .. }
        ))
    ));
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
async fn reordering_changes_only_the_order_of_one_entity_types_fields() {
    let (service, _dir) = service().await;
    for name in ["a", "b", "c"] {
        create_with_default(&service, EntityType::Item, name, "kept").await;
        define(&service, EntityType::Location, name, FieldType::Text).await;
    }

    let order = [key("c"), key("a"), key("b")];
    let reordered = service.reorder_fields(EntityType::Item, &order).await;

    let reordered = reordered.unwrap();
    assert_eq!(
        reordered,
        service.list_fields(EntityType::Item).await.unwrap()
    );
    assert_eq!(keys(&service, EntityType::Item).await, ["c", "a", "b"]);
    assert_eq!(keys(&service, EntityType::Location).await, ["a", "b", "c"]);
    for field in reordered {
        assert_eq!(field.field.name, field.key.as_str());
        assert_eq!(field.field.default_value, Some(json!("kept")));
    }
}

#[tokio::test]
async fn an_order_that_does_not_name_every_field_once_changes_nothing() {
    let (service, _dir) = service().await;
    for name in ["a", "b"] {
        define(&service, EntityType::Item, name, FieldType::Text).await;
    }

    for order in [
        vec!["b"],
        vec!["b", "b"],
        vec!["b", "a", "a"],
        vec!["b", "c"],
        vec!["c", "b", "a"],
    ] {
        let order: Vec<_> = order.into_iter().map(key).collect();
        let refused = service.reorder_fields(EntityType::Item, &order).await;
        assert!(
            matches!(refused, Err(ServiceError::Conflict(_))),
            "{order:?}"
        );
    }
    assert_eq!(keys(&service, EntityType::Item).await, ["a", "b"]);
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

#[tokio::test]
async fn creating_a_record_fills_in_only_the_defaults_it_leaves_out() {
    let (service, _dir) = service().await;
    create_with_default(&service, EntityType::Item, "vendor", "unknown").await;
    create_with_default(&service, EntityType::Item, "shelf", "A").await;
    create_with_default(&service, EntityType::Location, "room", "attic").await;
    let mut item = ItemDraft::new("saw");
    item.extra = extra(json!({"shelf": "B"}));

    let item_id = service.create_item(&item).await.unwrap().id;
    let location = service
        .create_location(&LocationDraft::new("bin"))
        .await
        .unwrap();

    let stored = service.get_item(item_id).await.unwrap().extra;
    assert_eq!(stored, extra(json!({"shelf": "B", "vendor": "unknown"})));
    assert_eq!(location.extra, extra(json!({"room": "attic"})));

    let removal = ItemPatch {
        extra: Some(extra(json!({"shelf": null, "vendor": null}))),
        ..ItemPatch::default()
    };
    let updated = service.patch_item(item_id, &removal).await;
    assert!(updated.unwrap().extra.is_empty());
    let removal = LocationPatch {
        extra: Some(extra(json!({"room": null}))),
        ..LocationPatch::default()
    };
    let updated = service.patch_location(location.id, &removal).await;
    assert!(updated.unwrap().extra.is_empty());
}

#[tokio::test]
async fn a_missing_record_is_reported_before_its_values_are_checked() {
    let (service, _dir) = service().await;
    let unknown = extra(json!({"unknown": 1}));

    for result in [
        service
            .patch_item(
                ItemId(99),
                &ItemPatch {
                    extra: Some(unknown.clone()),
                    ..ItemPatch::default()
                },
            )
            .await
            .map(drop),
        service
            .patch_location(
                LocationId(99),
                &LocationPatch {
                    extra: Some(unknown),
                    ..LocationPatch::default()
                },
            )
            .await
            .map(drop),
    ] {
        assert!(matches!(result, Err(ServiceError::NotFound { .. })));
    }
}

#[tokio::test]
async fn float_values_are_read_back_exactly() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "ratio", FieldType::Float).await;
    let mut draft = ItemDraft::new("x");
    // Without serde_json's float_roundtrip this parses to a neighbouring value.
    draft.extra = extra(json!({"ratio": 189.34415275559326}));

    let id = service.create_item(&draft).await.unwrap().id;

    assert_eq!(service.get_item(id).await.unwrap().extra, draft.extra);
}

#[tokio::test]
async fn record_writes_refuse_unknown_keys_and_unfit_values() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "watts", FieldType::Integer).await;
    define(&service, EntityType::Location, "room", FieldType::Text).await;
    let item = service.create_item(&ItemDraft::new("iron")).await.unwrap();
    let location = service
        .create_location(&LocationDraft::new("bin"))
        .await
        .unwrap();

    // Each entity type has its own fields, so the other one's key is unknown.
    for bad in [
        json!({"room": "attic"}),
        json!({"watts": "70"}),
        json!({"room": null}),
    ] {
        let mut draft = ItemDraft::new("changed");
        draft.extra = extra(bad);
        for result in [
            service.create_item(&draft).await,
            service
                .patch_item(
                    item.id,
                    &ItemPatch {
                        name: Some(draft.name.clone()),
                        extra: Some(draft.extra.clone()),
                        ..ItemPatch::default()
                    },
                )
                .await,
        ] {
            assert!(matches!(result, Err(ServiceError::Validation(_))));
        }
    }
    for bad in [json!({"watts": 70}), json!({"room": null})] {
        let mut draft = LocationDraft::new("changed");
        draft.extra = extra(bad);
        assert!(matches!(
            service.create_location(&draft).await,
            Err(ServiceError::Validation(_))
        ));
    }
    for bad in [
        json!({"watts": 70}),
        json!({"watts": null}),
        json!({"room": 1}),
    ] {
        let patch = LocationPatch {
            extra: Some(extra(bad)),
            ..LocationPatch::default()
        };
        assert!(matches!(
            service.patch_location(location.id, &patch).await,
            Err(ServiceError::Validation(_))
        ));
    }

    assert_eq!(
        service
            .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
            .await
            .unwrap()
            .items,
        [item]
    );
    assert_eq!(
        service
            .list_locations(PageRequest::default())
            .await
            .unwrap()
            .items,
        [location]
    );
}

async fn item_with(service: &Service, values: Value, archived: bool) -> ItemId {
    let mut draft = ItemDraft::new("thing");
    draft.extra = extra(values);
    draft.archived = archived;
    service.create_item(&draft).await.unwrap().id
}

async fn location_with(service: &Service, values: Value) -> LocationId {
    let mut draft = LocationDraft::new("place");
    draft.extra = extra(values);
    service.create_location(&draft).await.unwrap().id
}

fn choices(names: &[&str]) -> FieldDraft {
    let mut draft = FieldDraft::new("Radio", FieldType::Choice);
    draft.choices = names.iter().map(|&name| name.to_owned()).collect();
    draft.multi_choice = true;
    draft
}

#[tokio::test]
async fn a_field_changes_when_every_stored_value_still_fits() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "size", FieldType::Integer).await;
    define(&service, EntityType::Item, "spare", FieldType::Integer).await;
    service
        .create_field(EntityType::Item, &key("radio"), &choices(&["a", "b"]))
        .await
        .unwrap();
    let id = item_with(&service, json!({"size": 3, "radio": ["a"]}), false).await;
    let before = service.get_item(id).await.unwrap();

    for (name, draft) in [
        ("size", FieldDraft::new("Size in mm", FieldType::Float)),
        ("radio", choices(&["a", "c"])),
        ("spare", FieldDraft::new("Spare", FieldType::Date)),
    ] {
        let updated = service
            .update_field(EntityType::Item, &key(name), &draft)
            .await
            .unwrap();

        assert_eq!(updated.field, draft);
        let read = service.get_field(EntityType::Item, &key(name)).await;
        assert_eq!(read.unwrap(), updated);
    }
    assert_eq!(service.get_item(id).await.unwrap(), before);
    let missing = service
        .update_field(
            EntityType::Location,
            &key("size"),
            &FieldDraft::new("Size", FieldType::Float),
        )
        .await;
    assert!(matches!(missing, Err(ServiceError::FieldNotFound { .. })));
}

#[tokio::test]
async fn an_update_stores_every_part_as_validated_and_only_for_its_entity() {
    let (service, _dir) = service().await;
    for entity in [EntityType::Item, EntityType::Location] {
        define(&service, entity, "size", FieldType::Integer).await;
    }
    let other = service
        .get_field(EntityType::Location, &key("size"))
        .await
        .unwrap();
    let mut draft = FieldDraft::new(" Size ", FieldType::Float);
    draft.unit = Some(" mm ".to_owned());
    draft.default_value = Some(json!(2.5));
    draft.sort_order = 4;

    let updated = service
        .update_field(EntityType::Item, &key("size"), &draft)
        .await
        .unwrap();

    assert_eq!(updated.field, draft.validate().unwrap());
    let read = service.get_field(EntityType::Location, &key("size")).await;
    assert_eq!(read.unwrap(), other);
    let mut radio = choices(&[" Wi-Fi "]);
    radio.sort_order = 5;
    let updated = service
        .update_field(EntityType::Item, &key("size"), &radio)
        .await
        .unwrap();
    assert_eq!(updated.field, radio.validate().unwrap());
    draft.default_value = Some(json!("x"));
    let invalid = service
        .update_field(EntityType::Item, &key("size"), &draft)
        .await;
    assert!(matches!(invalid, Err(ServiceError::Validation(_))));
}

#[tokio::test]
async fn a_change_that_strands_values_is_refused_with_their_count() {
    let (service, _dir) = service().await;
    for entity in [EntityType::Item, EntityType::Location] {
        service
            .create_field(entity, &key("radio"), &choices(&["a", "b"]))
            .await
            .unwrap();
    }
    define(&service, EntityType::Location, "size", FieldType::Float).await;
    item_with(&service, json!({"radio": ["a", "b"]}), false).await;
    item_with(&service, json!({"radio": ["b"]}), true).await;
    item_with(&service, json!({"radio": ["a"]}), false).await;
    item_with(&service, json!({}), false).await;
    location_with(&service, json!({"radio": ["b"], "size": 2.5})).await;
    location_with(&service, json!({"size": 2})).await;
    let fields = service.list_fields(EntityType::Item).await.unwrap();

    for (entity, name, draft, unfit) in [
        (EntityType::Item, "radio", choices(&["a"]), 2),
        (
            EntityType::Item,
            "radio",
            FieldDraft::new("Radio", FieldType::Text),
            3,
        ),
        (
            EntityType::Location,
            "size",
            FieldDraft::new("Size", FieldType::Integer),
            1,
        ),
    ] {
        let result = service.update_field(entity, &key(name), &draft).await;

        assert!(
            matches!(
                result,
                Err(ServiceError::IncompatibleValues { count, .. }) if count == unfit
            ),
            "{result:?}"
        );
    }
    assert_eq!(service.list_fields(EntityType::Item).await.unwrap(), fields);
}

#[tokio::test]
async fn deleting_a_used_field_takes_an_explicit_discard() {
    let (service, _dir) = service().await;
    for entity in [EntityType::Item, EntityType::Location] {
        define(&service, entity, "note", FieldType::Text).await;
        define(&service, entity, "kept", FieldType::Text).await;
    }
    let used = item_with(&service, json!({"note": "x", "kept": "y"}), false).await;
    let archived = item_with(&service, json!({"note": "z"}), true).await;
    let unused = item_with(&service, json!({"kept": "y"}), false).await;
    let place = location_with(&service, json!({"note": "x", "kept": "y"})).await;
    let items = service
        .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
        .await
        .unwrap()
        .items;
    let locations = service
        .list_locations(PageRequest::default())
        .await
        .unwrap()
        .items;
    std::thread::sleep(std::time::Duration::from_millis(5));

    for (entity, holders) in [(EntityType::Item, 2), (EntityType::Location, 1)] {
        let result = service
            .delete_field(entity, &key("note"), FieldDeleteMode::RefuseIfUsed)
            .await;

        assert!(matches!(
            result,
            Err(ServiceError::FieldHasValues { count, .. }) if count == holders
        ));
    }
    assert_eq!(
        service
            .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
            .await
            .unwrap()
            .items,
        items
    );
    assert_eq!(
        service
            .list_locations(PageRequest::default())
            .await
            .unwrap()
            .items,
        locations
    );
    assert_eq!(keys(&service, EntityType::Item).await, ["kept", "note"]);

    let discarded = service
        .delete_field(
            EntityType::Location,
            &key("note"),
            FieldDeleteMode::DiscardValues,
        )
        .await;

    assert_eq!(discarded.unwrap(), 1);
    let after = service.get_location(place).await.unwrap();
    assert_eq!(after.extra, extra(json!({"kept": "y"})));
    assert!(after.updated_at > locations[0].updated_at);
    assert_eq!(
        service
            .list_items(&ArchivedFilter::Include.into(), PageRequest::default())
            .await
            .unwrap()
            .items,
        items
    );
    assert_eq!(keys(&service, EntityType::Location).await, ["kept"]);
    assert_eq!(keys(&service, EntityType::Item).await, ["kept", "note"]);
    let locations = service
        .list_locations(PageRequest::default())
        .await
        .unwrap()
        .items;

    define(&service, EntityType::Location, "note", FieldType::Text).await;
    let discarded = service
        .delete_field(
            EntityType::Item,
            &key("note"),
            FieldDeleteMode::DiscardValues,
        )
        .await;

    assert_eq!(discarded.unwrap(), 2);
    for (id, before, left) in [
        (used, &items[2], json!({"kept": "y"})),
        (archived, &items[1], json!({})),
    ] {
        let after = service.get_item(id).await.unwrap();
        assert_eq!(after.extra, extra(left));
        assert!(after.updated_at > before.updated_at);
    }
    assert_eq!(service.get_item(unused).await.unwrap(), items[0]);
    assert_eq!(
        service
            .list_locations(PageRequest::default())
            .await
            .unwrap()
            .items,
        locations
    );
    assert_eq!(keys(&service, EntityType::Item).await, ["kept"]);
    assert_eq!(keys(&service, EntityType::Location).await, ["kept", "note"]);
}

#[tokio::test]
async fn search_forgets_discarded_values() {
    let (service, _dir) = service().await;
    // A leading digit must still work as a JSON path.
    define(&service, EntityType::Item, "2nd_maker", FieldType::Text).await;
    let id = item_with(&service, json!({"2nd_maker": "Hakko"}), false).await;
    assert_eq!(
        service
            .search_items(
                "hakko",
                &ArchivedFilter::Include.into(),
                PageRequest::default()
            )
            .await
            .unwrap()
            .items
            .len(),
        1
    );

    service
        .delete_field(
            EntityType::Item,
            &key("2nd_maker"),
            FieldDeleteMode::DiscardValues,
        )
        .await
        .unwrap();

    assert!(
        service
            .search_items(
                "hakko",
                &ArchivedFilter::Include.into(),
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
                "thing",
                &ArchivedFilter::Include.into(),
                PageRequest::default()
            )
            .await
            .unwrap()
            .items[0]
            .id,
        id
    );
}

#[tokio::test]
async fn unused_fields_delete_and_missing_ones_are_reported() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "maker", FieldType::Text).await;
    let delete = |entity| {
        let service = service.clone();
        async move {
            let mode = FieldDeleteMode::RefuseIfUsed;
            service.delete_field(entity, &key("maker"), mode).await
        }
    };

    let other = delete(EntityType::Location).await;
    assert!(matches!(other, Err(ServiceError::FieldNotFound { .. })));
    assert_eq!(delete(EntityType::Item).await.unwrap(), 0);
    let again = delete(EntityType::Item).await;
    assert!(matches!(again, Err(ServiceError::FieldNotFound { .. })));
}

#[tokio::test]
async fn all_presets_apply_together_after_the_existing_fields() {
    use FieldType::{Boolean, Choice, Date, Float, Integer, Text, Url};
    let (service, _dir) = service().await;
    let mut own = FieldDraft::new("Own", Text);
    own.sort_order = 7;
    service
        .create_field(EntityType::Item, &key("own"), &own)
        .await
        .unwrap();

    let mut added = Vec::new();
    for preset in [
        FieldPreset::Purchases,
        FieldPreset::Product,
        FieldPreset::Hardware,
        FieldPreset::Consumables,
    ] {
        added.extend(service.apply_field_preset(preset).await.unwrap());
    }

    let listed = service.list_fields(EntityType::Item).await.unwrap();
    assert_eq!(listed[1..], added[..]);
    let sort_orders: Vec<i64> = listed.iter().map(|field| field.field.sort_order).collect();
    assert_eq!(sort_orders, (7..26).collect::<Vec<_>>());
    let typed: Vec<_> = added
        .iter()
        .map(|field| (field.key.as_str(), field.field.field_type))
        .collect();
    assert_eq!(
        typed,
        [
            ("purchase_date", Date),
            ("purchase_price", Float),
            ("vendor", Text),
            ("order_number", Text),
            ("purchase_url", Url),
            ("warranty_until", Date),
            ("manufacturer", Text),
            ("model", Text),
            ("serial_number", Text),
            ("product_url", Url),
            ("manual_url", Url),
            ("architecture", Choice),
            ("memory", Float),
            ("connectivity", Choice),
            ("expiry_date", Date),
            ("opened", Boolean),
            ("pack_size", Integer),
            ("minimum_quantity", Integer),
        ]
    );
    let memory = service.get_field(EntityType::Item, &key("memory")).await;
    assert_eq!(memory.unwrap().field.unit.as_deref(), Some("GB"));
    let item = item_with(
        &service,
        json!({"architecture": "arm64", "memory": 8, "connectivity": ["Wi-Fi", "LoRa"]}),
        false,
    )
    .await;
    assert_eq!(service.get_item(item).await.unwrap().extra.len(), 3);
    assert!(keys(&service, EntityType::Location).await.is_empty());
}

#[tokio::test]
async fn a_preset_starts_at_sort_order_zero_without_existing_fields() {
    let (service, _dir) = service().await;

    let added = service
        .apply_field_preset(FieldPreset::Consumables)
        .await
        .unwrap();

    assert_eq!(added, FieldPreset::Consumables.fields());
    assert_eq!(service.list_fields(EntityType::Item).await.unwrap(), added);
}

#[tokio::test]
async fn a_preset_with_a_taken_key_adds_nothing() {
    let (service, _dir) = service().await;
    // The last of the preset's keys, so earlier inserts have to be rolled back.
    define(
        &service,
        EntityType::Item,
        "warranty_until",
        FieldType::Text,
    )
    .await;

    let result = service.apply_field_preset(FieldPreset::Purchases).await;

    assert!(
        matches!(&result, Err(ServiceError::Conflict(message)) if message.contains("warranty_until")),
        "{result:?}"
    );
    assert_eq!(keys(&service, EntityType::Item).await, ["warranty_until"]);
}

#[tokio::test]
async fn a_preset_must_fit_under_the_field_limit() {
    let (service, _dir) = service().await;
    let size = FieldPreset::Consumables.fields().len();
    for n in 0..=MAX_FIELDS_PER_ENTITY - size {
        define(
            &service,
            EntityType::Item,
            &format!("f{n}"),
            FieldType::Text,
        )
        .await;
    }

    let over = service.apply_field_preset(FieldPreset::Consumables).await;

    assert!(matches!(
        over,
        Err(ServiceError::Validation(ValidationError::TooManyFields))
    ));
    let mode = FieldDeleteMode::RefuseIfUsed;
    service
        .delete_field(EntityType::Item, &key("f0"), mode)
        .await
        .unwrap();
    service
        .apply_field_preset(FieldPreset::Consumables)
        .await
        .unwrap();
    assert_eq!(
        keys(&service, EntityType::Item).await.len(),
        MAX_FIELDS_PER_ENTITY
    );
}

#[tokio::test]
async fn field_values_counts_all_types_sorted_by_count_then_case_insensitive_value() {
    let (service, _dir) = service().await;
    for (name, field_type) in [
        ("brand", FieldType::Text),
        ("watts", FieldType::Integer),
        ("weight", FieldType::Float),
        ("cordless", FieldType::Boolean),
        ("bought", FieldType::Date),
        ("manual", FieldType::Url),
    ] {
        define(&service, EntityType::Item, name, field_type).await;
    }
    let mut grade = FieldDraft::new("Grade", FieldType::Choice);
    grade.choices = ["Pro", "Home"].map(str::to_owned).to_vec();
    service
        .create_field(EntityType::Item, &key("grade"), &grade)
        .await
        .unwrap();
    service
        .create_field(
            EntityType::Item,
            &key("radio"),
            &choices(&["Wi-Fi", "LoRa", "Bluetooth"]),
        )
        .await
        .unwrap();
    define(&service, EntityType::Location, "zone", FieldType::Text).await;
    define(&service, EntityType::Location, "heated", FieldType::Boolean).await;

    item_with(
        &service,
        json!({
            "brand": "Makita",
            "watts": 70,
            "weight": 2.5,
            "cordless": true,
            "bought": "2025-01-10",
            "manual": "https://example.com/a",
            "grade": "Pro",
            "radio": ["Wi-Fi", "LoRa"]
        }),
        false,
    )
    .await;
    item_with(
        &service,
        json!({
            "brand": "Bosch",
            "watts": 70,
            "weight": 2.5,
            "cordless": true,
            "bought": "2025-01-10",
            "manual": "https://example.com/b",
            "grade": "Home",
            "radio": ["LoRa", "Bluetooth"]
        }),
        false,
    )
    .await;
    item_with(
        &service,
        json!({
            "brand": "Bosch",
            "watts": 120,
            "weight": 1.25,
            "cordless": false,
            "bought": "2024-06-01",
            "grade": "Pro",
            "radio": ["LoRa"]
        }),
        false,
    )
    .await;
    item_with(&service, json!({"brand": "alpha"}), false).await;
    // Archived item is excluded by default.
    item_with(
        &service,
        json!({"brand": "Makita", "cordless": false}),
        true,
    )
    .await;

    location_with(&service, json!({"zone": "north", "heated": true})).await;
    location_with(&service, json!({"zone": "Garage", "heated": false})).await;
    location_with(&service, json!({"zone": "Garage", "heated": true})).await;

    let count = |value: &str, count: i64| FieldValueCount {
        value: value.to_owned(),
        count,
    };
    let values = |entity, name| {
        let service = service.clone();
        async move {
            service
                .list_field_values(entity, &key(name), None, None)
                .await
                .unwrap()
        }
    };

    assert_eq!(
        values(EntityType::Item, "brand").await,
        [count("Bosch", 2), count("alpha", 1), count("Makita", 1)]
    );
    assert_eq!(
        values(EntityType::Item, "watts").await,
        [count("70", 2), count("120", 1)]
    );
    assert_eq!(
        values(EntityType::Item, "weight").await,
        [count("2.5", 2), count("1.25", 1)]
    );
    assert_eq!(
        values(EntityType::Item, "cordless").await,
        [count("true", 2), count("false", 1)]
    );
    assert_eq!(
        values(EntityType::Item, "bought").await,
        [count("2025-01-10", 2), count("2024-06-01", 1)]
    );
    assert_eq!(
        values(EntityType::Item, "manual").await,
        [
            count("https://example.com/a", 1),
            count("https://example.com/b", 1)
        ]
    );
    assert_eq!(
        values(EntityType::Item, "grade").await,
        [count("Pro", 2), count("Home", 1)]
    );
    assert_eq!(
        values(EntityType::Item, "radio").await,
        [count("LoRa", 3), count("Bluetooth", 1), count("Wi-Fi", 1)]
    );
    assert_eq!(
        values(EntityType::Location, "zone").await,
        [count("Garage", 2), count("north", 1)]
    );
    assert_eq!(
        values(EntityType::Location, "heated").await,
        [count("true", 2), count("false", 1)]
    );

    let included = ItemFilter::from(ArchivedFilter::Include);
    assert_eq!(
        service
            .list_field_values(EntityType::Item, &key("brand"), Some(&included), None)
            .await
            .unwrap(),
        [count("Bosch", 2), count("Makita", 2), count("alpha", 1)]
    );
}

#[tokio::test]
async fn field_values_scopes_items_and_rejects_location_filters_and_missing_keys() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "brand", FieldType::Text).await;
    define(&service, EntityType::Item, "volts", FieldType::Integer).await;
    define(&service, EntityType::Location, "zone", FieldType::Text).await;

    let room = service
        .create_location(&LocationDraft::new("Room"))
        .await
        .unwrap()
        .id;
    let mut drawer_draft = LocationDraft::new("Drawer");
    drawer_draft.parent_id = Some(room);
    let drawer = service.create_location(&drawer_draft).await.unwrap().id;
    let tag = service.create_tag("power").await.unwrap().id;

    let mut drill = ItemDraft::new("Cordless drill");
    drill.location_id = Some(drawer);
    drill.extra = extra(json!({"brand": "Makita", "volts": 18}));
    let drill_id = service.create_item(&drill).await.unwrap().id;
    service.add_item_tag(drill_id, tag).await.unwrap();

    let mut saw = ItemDraft::new("Hand saw");
    saw.location_id = Some(room);
    saw.extra = extra(json!({"brand": "Bahco", "volts": 0}));
    service.create_item(&saw).await.unwrap();

    let filter = ItemFilter {
        archived: ArchivedFilter::Exclude,
        location: Some(LocationFilter {
            id: room,
            nested: true,
        }),
        tags: vec![tag],
        fields: vec![FieldFilter::parse("volts=18").unwrap()],
        ..ItemFilter::default()
    };
    let scoped = service
        .list_field_values(
            EntityType::Item,
            &key("brand"),
            Some(&filter),
            Some("drill"),
        )
        .await
        .unwrap();
    assert_eq!(
        scoped,
        [FieldValueCount {
            value: "Makita".to_owned(),
            count: 1
        }]
    );

    let blank_q = service
        .list_field_values(EntityType::Item, &key("brand"), None, Some("   "))
        .await
        .unwrap();
    assert!(blank_q.is_empty());

    let missing = service
        .list_field_values(EntityType::Location, &key("brand"), None, None)
        .await;
    assert!(matches!(missing, Err(ServiceError::FieldNotFound { .. })));

    let loc_filtered = service
        .list_field_values(
            EntityType::Location,
            &key("zone"),
            Some(&ItemFilter::default()),
            None,
        )
        .await;
    assert!(matches!(
        loc_filtered,
        Err(ServiceError::Validation(
            ValidationError::LocationFieldFiltersNotAllowed
        ))
    ));

    let long_q = "a".repeat(MAX_SEARCH_QUERY_LEN + 1);
    let too_long = service
        .list_field_values(EntityType::Item, &key("brand"), None, Some(&long_q))
        .await;
    assert!(matches!(
        too_long,
        Err(ServiceError::Validation(
            ValidationError::SearchQueryTooLong { .. }
        ))
    ));
}

#[tokio::test]
async fn field_values_preserves_float_precision_and_merges_equal_numbers() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "ratio", FieldType::Float).await;

    let precise = "189.34415275559326";
    let precise_json: serde_json::Value = serde_json::from_str(precise).unwrap();
    let large_a: i64 = 9_007_199_254_740_992;
    let large_b: i64 = 9_007_199_254_740_993;
    let max_u64: u64 = u64::MAX;
    item_with(&service, json!({"ratio": precise_json}), false).await;
    item_with(&service, json!({"ratio": 8}), false).await;
    item_with(&service, json!({"ratio": 8.0}), false).await;
    item_with(&service, json!({"ratio": large_a}), false).await;
    item_with(&service, json!({"ratio": large_b}), false).await;
    item_with(&service, json!({"ratio": max_u64}), false).await;

    let values = service
        .list_field_values(EntityType::Item, &key("ratio"), None, None)
        .await
        .unwrap();
    assert_eq!(
        values,
        [
            FieldValueCount {
                value: "8".to_owned(),
                count: 2
            },
            FieldValueCount {
                value: max_u64.to_string(),
                count: 1
            },
            FieldValueCount {
                value: precise.to_owned(),
                count: 1
            },
            FieldValueCount {
                value: large_a.to_string(),
                count: 1
            },
            FieldValueCount {
                value: large_b.to_string(),
                count: 1
            },
        ]
    );

    // Every returned float string round-trips back through the item filter.
    for (value, expected) in [
        (precise.to_owned(), 1),
        ("8".to_owned(), 2),
        (large_a.to_string(), 1),
        (large_b.to_string(), 1),
    ] {
        let filtered = service
            .list_items(
                &ItemFilter {
                    fields: vec![FieldFilter::parse(&format!("ratio={value}")).unwrap()],
                    ..Default::default()
                },
                PageRequest::default(),
            )
            .await
            .unwrap();
        assert_eq!(filtered.total, expected, "filter ratio={value}");
    }
}
