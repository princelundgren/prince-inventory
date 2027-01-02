mod common;

use common::{define, problem, serve};
use prince_inventory_core::{
    EntityType, FieldDefinition, FieldDeletion, FieldType, FieldValueCount, ItemDraft,
    LocationDraft, MAX_SEARCH_QUERY_LEN,
};
use reqwest::header;
use serde_json::json;

#[tokio::test]
async fn a_field_is_created_replaced_and_deleted_with_its_values() {
    let (base, service, _dir) = serve().await;
    let http = common::http();
    let url = format!("{base}/fields/item/size");

    let created = http
        .post(&url)
        .json(&json!({"name": "Size", "field_type": "integer"}));
    let created = created.send().await.unwrap();

    assert_eq!(created.status(), 201);
    assert_eq!(
        created.headers()[header::LOCATION],
        "/api/v1/fields/item/size"
    );
    let replaced = http
        .put(&url)
        .json(&json!({"name": "Length", "field_type": "float"}));
    let replaced: FieldDefinition = replaced.send().await.unwrap().json().await.unwrap();
    assert_eq!(
        (replaced.field.name.as_str(), replaced.entity_type),
        ("Length", EntityType::Item)
    );
    let read = http.get(&url).send().await.unwrap();
    assert_eq!(read.json::<FieldDefinition>().await.unwrap(), replaced);
    let listed = http
        .get(format!("{base}/fields/item"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        listed.json::<Vec<FieldDefinition>>().await.unwrap(),
        [replaced]
    );
    let mut draft = ItemDraft::new("screw");
    draft.extra.insert("size".to_owned(), json!(3));
    service.create_item(&draft).await.unwrap();
    let kept = http.delete(&url).send().await.unwrap();
    problem(kept, 409, "field_has_values").await;
    let as_text = json!({"name": "Length", "field_type": "text"});
    let kept = http.put(&url).json(&as_text).send().await.unwrap();
    problem(kept, 409, "incompatible_values").await;
    for query in ["?mode=shred", "?force=true"] {
        let refused = http.delete(format!("{url}{query}")).send().await.unwrap();
        problem(refused, 400, "invalid_request").await;
    }
    let deleted = http
        .delete(format!("{url}?mode=discard_values"))
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.json::<FieldDeletion>().await.unwrap().discarded, 1);
    problem(http.get(&url).send().await.unwrap(), 404, "not_found").await;
}

#[tokio::test]
async fn a_bad_field_path_or_body_is_refused() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();
    let draft = json!({"name": "Size", "field_type": "integer"});

    for path in ["fields/tag/size", "fields/item/Not-A-Key"] {
        let refused = http.post(format!("{base}/{path}")).json(&draft).send();
        problem(refused.await.unwrap(), 400, "invalid_request").await;
    }
    let url = format!("{base}/fields/item/size");
    let typo = json!({"name": "Size", "field_type": "integer", "units": "mm"});
    let refused = http.post(&url).json(&typo).send().await.unwrap();
    problem(refused, 422, "validation").await;
}

#[tokio::test]
async fn fields_are_put_in_a_new_order() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();
    for key in ["a", "b"] {
        let draft = json!({"name": key, "field_type": "text"});
        let request = http.post(format!("{base}/fields/item/{key}")).json(&draft);
        assert_eq!(request.send().await.unwrap().status(), 201);
    }
    let reorder = |body| http.put(format!("{base}/fields/item")).json(&body).send();

    let reordered = reorder(json!({"keys": ["b", "a"]})).await.unwrap();

    assert_eq!(reordered.status(), 200);
    let fields: Vec<FieldDefinition> = reordered.json().await.unwrap();
    let keys: Vec<_> = fields.iter().map(|field| field.key.as_str()).collect();
    assert_eq!(keys, ["b", "a"]);
    let incomplete = reorder(json!({"keys": ["b"]})).await.unwrap();
    problem(incomplete, 409, "conflict").await;
    let extra_member = reorder(json!({"keys": ["b", "a"], "extra": true}));
    problem(extra_member.await.unwrap(), 422, "validation").await;
}

#[tokio::test]
async fn a_preset_adds_item_fields_once() {
    let (base, _service, _dir) = serve().await;
    let http = common::http();
    let apply = || {
        let request = http.post(format!("{base}/fields/presets"));
        request.json(&json!({"preset": "purchases"})).send()
    };

    let added = apply().await.unwrap();

    assert_eq!(added.status(), 201);
    assert_eq!(added.headers()[header::LOCATION], "/api/v1/fields/item");
    let added: Vec<FieldDefinition> = added.json().await.unwrap();
    let listed = http
        .get(format!("{base}/fields/item"))
        .send()
        .await
        .unwrap();
    assert_eq!(listed.json::<Vec<FieldDefinition>>().await.unwrap(), added);
    problem(apply().await.unwrap(), 409, "conflict").await;
    let extra_member = json!({"preset": "purchases", "extra": true});
    let request = http.post(format!("{base}/fields/presets"));
    let refused = request.json(&extra_member).send().await.unwrap();
    problem(refused, 422, "validation").await;
}

#[tokio::test]
async fn field_values_endpoint_returns_counts_and_enforces_filters() {
    let (base, service, _dir) = serve().await;
    let http = common::http();
    define(&service, EntityType::Item, "brand", FieldType::Text).await;
    define(&service, EntityType::Location, "zone", FieldType::Text).await;

    let room = service
        .create_location(&LocationDraft::new("Room"))
        .await
        .unwrap()
        .id;
    let mut drawer_draft = LocationDraft::new("Drawer");
    drawer_draft.parent_id = Some(room);
    drawer_draft.extra.insert("zone".to_owned(), json!("A"));
    let drawer = service.create_location(&drawer_draft).await.unwrap().id;
    let tag = service.create_tag("tools").await.unwrap().id;

    for (name, location, brand, archived, tagged) in [
        ("Drill", Some(drawer), "Makita", false, true),
        ("Driver", Some(room), "Makita", false, false),
        ("Saw", Some(room), "Bosch", false, true),
        ("Old drill", Some(drawer), "Bosch", true, true),
    ] {
        let mut draft = ItemDraft::new(name);
        draft.location_id = location;
        draft.archived = archived;
        draft.extra.insert("brand".to_owned(), json!(brand));
        let id = service.create_item(&draft).await.unwrap().id;
        if tagged {
            service.add_item_tag(id, tag).await.unwrap();
        }
    }

    let get = async |path: &str| http.get(format!("{base}/{path}")).send().await.unwrap();

    let active: Vec<FieldValueCount> = get("fields/item/brand/values").await.json().await.unwrap();
    assert_eq!(
        active,
        [
            FieldValueCount {
                value: "Makita".to_owned(),
                count: 2
            },
            FieldValueCount {
                value: "Bosch".to_owned(),
                count: 1
            }
        ]
    );

    let scoped: Vec<FieldValueCount> = get(&format!(
        "fields/item/brand/values?location={}&nested=true&tag={}&q=drill&archived=include",
        room.0, tag.0
    ))
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(
        scoped,
        [
            FieldValueCount {
                value: "Bosch".to_owned(),
                count: 1
            },
            FieldValueCount {
                value: "Makita".to_owned(),
                count: 1
            }
        ]
    );

    let loc_values: Vec<FieldValueCount> = get("fields/location/zone/values")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        loc_values,
        [FieldValueCount {
            value: "A".to_owned(),
            count: 1
        }]
    );

    // Unknown field key -> 404
    problem(get("fields/item/missing/values").await, 404, "not_found").await;
    problem(get("fields/location/brand/values").await, 404, "not_found").await;

    // Item-only filters on location fields -> 422
    for query in [
        "archived=exclude",
        "archived=include",
        "location=1",
        "nested=true",
        "tag=1",
        "tag_mode=any",
        "field=brand%3DMakita",
        "field_min=brand%3D1",
        "field_max=brand%3D1",
        "q=drill",
        "name=drill",
        "quantity_min=1",
        "quantity_max=1",
        "created_from=2027-01-01T00:00:00Z",
        "created_before=2027-01-01T00:00:00Z",
        "updated_from=2027-01-01T00:00:00Z",
        "updated_before=2027-01-01T00:00:00Z",
    ] {
        problem(
            get(&format!("fields/location/zone/values?{query}")).await,
            422,
            "validation",
        )
        .await;
    }

    // Multi-select OR within the same field key and tag_mode=any on item field values
    let tag2 = service.create_tag("cordless").await.unwrap().id;
    service
        .add_item_tag(prince_inventory_core::ItemId(2), tag2)
        .await
        .unwrap();
    let or_brands: Vec<FieldValueCount> =
        get("fields/item/brand/values?field=brand%3DMakita&field=brand%3DBosch")
            .await
            .json()
            .await
            .unwrap();
    assert_eq!(
        or_brands,
        [
            FieldValueCount {
                value: "Makita".to_owned(),
                count: 2
            },
            FieldValueCount {
                value: "Bosch".to_owned(),
                count: 1
            }
        ]
    );
    let any_tags: Vec<FieldValueCount> = get(&format!(
        "fields/item/brand/values?tag={}&tag={}&tag_mode=any",
        tag.0, tag2.0
    ))
    .await
    .json()
    .await
    .unwrap();
    assert_eq!(
        any_tags,
        [
            FieldValueCount {
                value: "Makita".to_owned(),
                count: 2
            },
            FieldValueCount {
                value: "Bosch".to_owned(),
                count: 1
            }
        ]
    );
    let all_tags: Vec<FieldValueCount> = get(&format!(
        "fields/item/brand/values?tag={}&tag={}&tag_mode=all",
        tag.0, tag2.0
    ))
    .await
    .json()
    .await
    .unwrap();
    assert!(all_tags.is_empty());

    // Invalid item filters match list_items / search_items
    let long_q = format!("q={}", "a".repeat(MAX_SEARCH_QUERY_LEN + 1));
    let too_many_tags = "tag=1&".repeat(21);
    for (query, status, code) in [
        ("nested=true", 422, "validation"),
        ("location=999", 404, "not_found"),
        ("tag=999", 404, "not_found"),
        ("field=unknown%3D1", 422, "validation"),
        (long_q.as_str(), 422, "validation"),
        (too_many_tags.as_str(), 422, "validation"),
        ("unknown=1", 400, "invalid_request"),
        ("archived=", 400, "invalid_request"),
    ] {
        problem(
            get(&format!("fields/item/brand/values?{query}")).await,
            status,
            code,
        )
        .await;
    }
}
