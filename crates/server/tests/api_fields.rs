mod common;

use common::{problem, serve};
use prince_inventory_core::{EntityType, FieldDefinition, FieldDeletion, ItemDraft};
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
