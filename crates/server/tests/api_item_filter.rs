mod common;

use common::{define, problem, serve};
use prince_inventory_core::{
    EntityType, FieldDraft, FieldKey, FieldType, Item, ItemDraft, LocationDraft, LocationId, Page,
    Quantity,
};
use prince_inventory_server::db;
use prince_inventory_server::service::Service;
use serde_json::{Value, json};

async fn location(service: &Service, name: &str, parent: Option<LocationId>) -> LocationId {
    let mut draft = LocationDraft::new(name);
    draft.parent_id = parent;
    service.create_location(&draft).await.unwrap().id
}

/// Fills an inventory where every name starts with "part", so a search for that finds what the
/// list does. Location 1 holds 2, which holds 3; 4 is beside them. Tag 1 is "small", tag 2 "blue".
async fn fill(service: &Service) {
    let room = location(service, "room", None).await;
    let shelf = location(service, "shelf", Some(room)).await;
    let drawer = location(service, "drawer", Some(shelf)).await;
    let shed = location(service, "shed", None).await;
    let small = service.create_tag("small").await.unwrap().id;
    let blue = service.create_tag("blue").await.unwrap().id;
    for (key, field_type) in [
        ("note", FieldType::Text),
        ("volts", FieldType::Integer),
        ("weight", FieldType::Float),
        ("works", FieldType::Boolean),
        ("bought", FieldType::Date),
    ] {
        define(service, EntityType::Item, key, field_type).await;
    }
    let mut grade = FieldDraft::new("grade", FieldType::Choice);
    grade.choices = ["home", "pro"].map(str::to_owned).to_vec();
    let grade_key = FieldKey::parse("grade").unwrap();
    service
        .create_field(EntityType::Item, &grade_key, &grade)
        .await
        .unwrap();
    let mut uses = FieldDraft::new("uses", FieldType::Choice);
    uses.choices = ["home", "work"].map(str::to_owned).to_vec();
    uses.multi_choice = true;
    let key = FieldKey::parse("uses").unwrap();
    service
        .create_field(EntityType::Item, &key, &uses)
        .await
        .unwrap();

    for (name, place, tags, extra, archived) in [
        (
            "part a",
            Some(room),
            &[small][..],
            json!({"note": "a=b", "volts": 12, "works": true, "bought": "2026-01-10", "grade": "pro"}),
            false,
        ),
        (
            "part b",
            Some(shelf),
            &[small, blue],
            json!({"note": "A=B", "volts": 5, "weight": 2, "bought": "2026-02-20", "grade": "home", "uses": ["work", "home"]}),
            false,
        ),
        (
            "part c",
            Some(drawer),
            &[blue],
            json!({"note": "12", "weight": 2.5, "works": false, "uses": ["home"]}),
            false,
        ),
        ("part d", Some(shed), &[], json!({"volts": 12}), true),
        (
            "part e",
            None,
            &[small],
            json!({"weight": 9_007_199_254_740_993_i64}),
            false,
        ),
    ] {
        let mut draft = ItemDraft::new(name);
        draft.parent_id = place;
        draft.extra = extra.as_object().unwrap().clone();
        draft.archived = archived;
        let item = service.create_item(&draft).await.unwrap().id;
        for &tag in tags {
            service.add_item_tag(item, tag).await.unwrap();
        }
    }
}

#[tokio::test]
async fn the_list_and_the_search_take_the_same_filters() {
    let (base, service, _dir) = serve().await;
    fill(&service).await;
    let http = common::http();

    for (query, expected) in [
        ("", "abce"),
        ("parent=1", "a"),
        ("parent=1&nested=false", "a"),
        ("parent=1&nested=true", "abc"),
        ("parent=2&nested=true", "bc"),
        ("parent=4", ""),
        ("parent=4&archived=include", "d"),
        ("tag=1", "abe"),
        ("tag=1&tag=2", "b"),
        ("tag=1&tag=2&tag_mode=all", "b"),
        ("tag=1&tag=2&tag_mode=any", "abce"),
        ("tag=1&tag=1", "abe"),
        ("tag_mode=any", "abce"),
        ("field=note%3Da%3Db", "a"),
        ("field=note%3D12", "c"),
        ("field=note%3Da", ""),
        ("field=note%3Da%3Db&field=note%3D12", "ac"),
        ("field=volts%3D12", "a"),
        ("field=volts%3D12&field=volts%3D5", "ab"),
        ("field=volts%3D12&archived=include", "ad"),
        ("field=weight%3D2", "b"),
        ("field=weight%3D2.0", "b"),
        ("field=weight%3D2.5", "c"),
        ("field=weight%3D2&field=weight%3D2.5", "bc"),
        ("field=weight%3D9007199254740993", "e"),
        ("field=works%3Dtrue", "a"),
        ("field=works%3Dfalse", "c"),
        ("field=works%3Dtrue&field=works%3Dfalse", "ac"),
        ("field=bought%3D2026-01-10&field=bought%3D2026-02-20", "ab"),
        ("field=grade%3Dpro&field=grade%3Dhome", "ab"),
        ("field=uses%3Dhome", "bc"),
        ("field=uses%3Dhome&field=uses%3Dwork", "bc"),
        ("field=volts%3D5&field=weight%3D2", "b"),
        ("field=volts%3D12&field=volts%3D5&field=grade%3Dhome", "b"),
        ("parent=1&nested=true&tag=2&field=uses%3Dhome", "bc"),
        ("parent=3&tag=1", ""),
        ("field_min=volts%3D12", "a"),
        ("field_min=volts%3D13", ""),
        ("field_max=volts%3D5", "b"),
        ("field_max=volts%3D4", ""),
        ("field_min=volts%3D5.5", "a"),
        ("field_max=volts%3D11.5", "b"),
        ("field_min=volts%3D5&field_max=volts%3D12", "ab"),
        ("field_min=volts%3D12&field_max=volts%3D5", ""),
        ("field_min=volts%3D12&archived=include", "ad"),
        ("field_min=weight%3D2.5", "ce"),
        ("field_max=weight%3D2", "b"),
        ("field_max=weight%3D2.5", "bc"),
        ("field_min=weight%3D9007199254740993", "e"),
        ("field_min=weight%3D9007199254740994", ""),
        ("field_max=weight%3D9007199254740992", "bc"),
        ("field_max=weight%3D9007199254740992.0", "bc"),
        ("field_min=volts%3D5&field_min=volts%3D12", "a"),
        ("field_max=volts%3D12&field_max=volts%3D5", "b"),
        ("field_min=volts%3D1&field_min=weight%3D1", "b"),
        ("field_max=volts%3D12&field=grade%3Dhome", "b"),
        ("field_min=weight%3D1&parent=1&nested=true&tag=1", "b"),
    ] {
        for path in ["items?", "search?q=part&"] {
            let request = http.get(format!("{base}/{path}{query}"));
            let answer = request.send().await.unwrap();
            assert_eq!(answer.status(), 200, "{path}{query}");
            let page: Page<Item> = answer.json().await.unwrap();

            let mut found: Vec<&str> = page
                .items
                .iter()
                .map(|item| item.name.trim_start_matches("part "))
                .collect();
            found.sort_unstable();
            assert_eq!(found.concat(), expected, "{path}{query}");
            assert_eq!(page.total, expected.len() as i64, "{path}{query}");
        }
    }
    let first = http.get(format!("{base}/items?tag=1&limit=1&offset=1"));
    let page: Page<Item> = first.send().await.unwrap().json().await.unwrap();
    assert_eq!((page.items[0].name.as_str(), page.total), ("part b", 3));
}

#[tokio::test]
async fn a_filter_that_cannot_be_met_as_asked_is_refused() {
    let (base, service, _dir) = serve().await;
    fill(&service).await;
    let http = common::http();
    let too_many_tags = "tag=1&".repeat(21);
    let too_many_fields = "field=volts%3D12&".repeat(21);
    let too_many_minimums = "field_min=volts%3D12&".repeat(21);
    let too_many_maximums = "field_max=volts%3D12&".repeat(21);

    for (query, status, code) in [
        ("parent=9", 404, "not_found"),
        ("parent=9&nested=true", 404, "not_found"),
        ("tag=1&tag=9", 404, "not_found"),
        ("nested=true", 422, "validation"),
        ("location=1", 400, "invalid_request"),
        ("nested=false", 422, "validation"),
        ("field=colour%3Dred", 422, "validation"),
        ("field=volts", 422, "validation"),
        ("field=volts%3Dmany", 422, "validation"),
        ("field=volts%3D", 422, "validation"),
        ("field=note%3D", 422, "validation"),
        ("field=uses%3Dplay", 422, "validation"),
        (too_many_tags.as_str(), 422, "validation"),
        (too_many_fields.as_str(), 422, "validation"),
        (too_many_minimums.as_str(), 422, "validation"),
        (too_many_maximums.as_str(), 422, "validation"),
        ("field_min=colour%3D1", 422, "validation"),
        ("field_max=colour%3D1", 422, "validation"),
        ("field_min=volts", 422, "validation"),
        ("field_min=volts%3D", 422, "validation"),
        ("field_max=volts%3Dmany", 422, "validation"),
        ("field_min=weight%3Dinf", 422, "validation"),
        ("field_max=weight%3DNaN", 422, "validation"),
        ("field_max=weight%3D1e400", 422, "validation"),
        ("field_min=note%3D1", 422, "validation"),
        ("field_min=works%3D1", 422, "validation"),
        ("field_max=bought%3D2026", 422, "validation"),
        ("field_max=uses%3D1", 422, "validation"),
        ("parent=", 400, "invalid_request"),
        ("parent=1&parent=2", 400, "invalid_request"),
        ("parent=1&nested=", 400, "invalid_request"),
        ("tag=", 400, "invalid_request"),
        ("tag=small", 400, "invalid_request"),
        ("tags=1", 400, "invalid_request"),
        ("limit=", 400, "invalid_request"),
        ("limit=1&limit=2", 400, "invalid_request"),
        ("offset=", 400, "invalid_request"),
        ("archived=", 400, "invalid_request"),
        ("tag_mode=", 400, "invalid_request"),
        ("tag_mode=some", 400, "invalid_request"),
        ("tag_mode=all&tag_mode=any", 400, "invalid_request"),
    ] {
        // A search without words finds nothing, but a bad filter is still an error.
        for path in ["items?", "search?q=part&", "search?q=&"] {
            let request = http.get(format!("{base}/{path}{query}"));
            let answer = request.send().await.unwrap();
            assert_eq!(answer.status(), status, "{path}{query}");
            problem(answer, status, code).await;
        }
    }
}

#[tokio::test]
async fn a_bound_is_compared_exactly_at_the_ends_of_the_integers() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Item, "serial", FieldType::Integer).await;
    for (name, serial) in [("low", i64::MIN), ("high", i64::MAX)] {
        let mut draft = ItemDraft::new(name);
        draft.extra.insert("serial".to_owned(), serial.into());
        service.create_item(&draft).await.unwrap();
    }
    let http = common::http();

    for (query, expected) in [
        ("field_min=serial%3D9223372036854775807", &["high"][..]),
        ("field_min=serial%3D9223372036854775808", &[]),
        ("field_max=serial%3D9223372036854775806", &["low"]),
        ("field_max=serial%3D-9223372036854775808", &["low"]),
        ("field_min=serial%3D-9223372036854775807", &["high"]),
    ] {
        let request = http.get(format!("{base}/items?{query}"));
        let page: Page<Item> = request.send().await.unwrap().json().await.unwrap();

        let names: Vec<&str> = page.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, expected, "{query}");
    }
}

#[tokio::test]
async fn field_values_and_tag_counts_take_bounds() {
    let (base, service, _dir) = serve().await;
    fill(&service).await;
    let http = common::http();

    for (path, expected) in [
        (
            "fields/item/note/values?field_min=volts%3D12",
            json!([{"value": "a=b", "count": 1}]),
        ),
        (
            "fields/item/note/values?field_max=volts%3D5&q=part",
            json!([{"value": "A=B", "count": 1}]),
        ),
        (
            "tags/counts?field_min=volts%3D12",
            json!([{"id": 1, "name": "small", "count": 1}]),
        ),
        (
            "tags/counts?field_max=volts%3D5&q=part",
            json!([{"id": 2, "name": "blue", "count": 1}, {"id": 1, "name": "small", "count": 1}]),
        ),
    ] {
        let answer = http.get(format!("{base}/{path}")).send().await.unwrap();

        assert_eq!(answer.json::<Value>().await.unwrap(), expected, "{path}");
    }
}

#[tokio::test]
async fn the_api_document_lists_the_filters_as_repeatable() {
    let document = serde_json::to_value(prince_inventory_server::openapi_document()).unwrap();

    for path in [
        "/api/v1/items",
        "/api/v1/search",
        "/api/v1/fields/{entity_type}/{key}/values",
        "/api/v1/tags/counts",
        "/api/v1/items/ranges",
    ] {
        let parameters = document["paths"][path]["get"]["parameters"]
            .as_array()
            .unwrap();
        let schema_type = |name: &str| -> &Value {
            let parameter = parameters.iter().find(|it| it["name"] == name).unwrap();
            assert_ne!(parameter["required"], true, "{path} {name}");
            &parameter["schema"]["type"]
        };
        for name in ["tag", "field", "field_min", "field_max"] {
            assert_eq!(schema_type(name), "array", "{path} {name}");
        }
        for name in ["parent", "nested", "tag_mode"] {
            schema_type(name);
        }
    }
}

/// The names the list answers for `query`, sorted.
async fn listed(base: &str, query: &str) -> Vec<String> {
    let request = common::http().get(format!("{base}/items?{query}"));
    let answer = request.send().await.unwrap();
    assert_eq!(answer.status(), 200, "{query}");
    let page: Page<Item> = answer.json().await.unwrap();
    let mut names: Vec<String> = page.items.into_iter().map(|item| item.name).collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn a_name_filter_finds_any_part_of_a_name_ignoring_case() {
    let (base, service, _dir) = serve().await;
    for name in ["Ångstrykjärn", "Angle grinder"] {
        service.create_item(&ItemDraft::new(name)).await.unwrap();
    }

    assert_eq!(listed(&base, "name=%C3%85NG").await, ["Ångstrykjärn"]);
    assert_eq!(listed(&base, "name=STRYKJ%C3%84").await, ["Ångstrykjärn"]);
    assert_eq!(listed(&base, "name=rind").await, ["Angle grinder"]);
    assert_eq!(listed(&base, "name=saw").await, [""; 0]);
    assert_eq!(listed(&base, "name=%20").await.len(), 2);
}

#[tokio::test]
async fn quantity_bounds_include_the_bound() {
    let (base, service, _dir) = serve().await;
    for (name, quantity) in [("none", 0), ("pair", 2), ("many", 9)] {
        let mut draft = ItemDraft::new(name);
        draft.quantity = Quantity::new(quantity).unwrap();
        service.create_item(&draft).await.unwrap();
    }

    assert_eq!(listed(&base, "quantity_max=0").await, ["none"]);
    assert_eq!(
        listed(&base, "quantity_min=2&quantity_max=2").await,
        ["pair"]
    );
    assert_eq!(listed(&base, "quantity_min=2").await, ["many", "pair"]);
}

#[tokio::test]
async fn dates_count_from_an_instant_up_to_but_not_including_another() {
    let (base, service, dir) = serve().await;
    service.create_item(&ItemDraft::new("lamp")).await.unwrap();
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    sqlx::query(
        "UPDATE items SET created_at = '2027-01-01T23:00:00.000Z', \
         updated_at = '2027-02-01T12:00:00.500Z'",
    )
    .execute(&pool)
    .await
    .unwrap();

    for (query, found) in [
        ("created_from=2027-01-01T23:00:00Z", true),
        ("created_from=2027-01-02T00:00:00%2B01:00", true),
        ("created_from=2027-01-01T23:00:00.001Z", false),
        ("created_before=2027-01-01T23:00:00Z", false),
        ("created_from=2027-01-01T23:00:00.0001Z", false),
        ("created_before=2027-01-01T23:00:00.0001Z", true),
        ("created_before=2027-01-01T23:00:00.001Z", true),
        ("updated_from=2027-02-01T12:00:00.500Z", true),
        ("updated_from=2027-02-01T12:00:00.501Z", false),
        ("updated_before=2027-02-01T12:00:00.500Z", false),
        ("updated_before=2027-02-02T00:00:00Z", true),
    ] {
        assert_eq!(!listed(&base, query).await.is_empty(), found, "{query}");
    }
}

#[tokio::test]
async fn an_item_property_filter_that_cannot_be_read_is_refused() {
    let (base, _service, _dir) = serve().await;
    let long = format!("name={}", "x".repeat(101));

    for query in [
        long.as_str(),
        "quantity_min=-1",
        "created_from=now",
        "created_from=2027-01-02",
        "updated_before=2027-13-01T00:00:00Z",
        "created_from=2027-01-31T00:00:00",
        "created_from=2027-01-31T00:00",
        "created_from=2027-02-31T00:00:00Z",
        "created_from=2027-01-31T24:00:00Z",
        "created_from=2027-01-31T00:00:00Z%20",
        "created_from=2027-01-31T00:00:00Z%5BUTC%5D",
        "created_from=2027-01-31T00:00:00,5Z",
    ] {
        let request = common::http().get(format!("{base}/items?{query}"));
        let answer = request.send().await.unwrap();
        problem(answer, 422, "validation").await;
    }
}

#[tokio::test]
async fn search_field_values_and_tag_counts_take_the_item_property_filters() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Item, "note", FieldType::Text).await;
    let tag = service.create_tag("small").await.unwrap().id;
    for (name, note) in [("part ring", "gold"), ("part nail", "iron")] {
        let mut draft = ItemDraft::new(name);
        draft.extra = json!({ "note": note }).as_object().unwrap().clone();
        let item = service.create_item(&draft).await.unwrap().id;
        service.add_item_tag(item, tag).await.unwrap();
    }
    let http = common::http();
    let get = |path: &str| {
        let request = http.get(format!("{base}/{path}"));
        async move { request.send().await.unwrap().json::<Value>().await.unwrap() }
    };

    let found = get("search?q=part&name=ring").await;
    let values = get("fields/item/note/values?name=ring").await;
    let searched_values = get("fields/item/note/values?q=part&quantity_min=2").await;
    let counts = get("tags/counts?name=ring").await;
    let searched_counts = get("tags/counts?q=part&quantity_max=0").await;

    assert_eq!(found["total"], 1);
    assert_eq!(values, json!([{"value": "gold", "count": 1}]));
    assert_eq!(searched_values, json!([]));
    assert_eq!(counts[0]["count"], 1);
    assert_eq!(searched_counts, json!([]));
}

#[tokio::test]
async fn ranges_span_the_matching_items() {
    let (base, service, dir) = serve().await;
    for (name, quantity) in [("bolt", 0), ("nut", 2), ("nail", 9)] {
        let mut draft = ItemDraft::new(name);
        draft.quantity = Quantity::new(quantity).unwrap();
        service.create_item(&draft).await.unwrap();
    }
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    let pool = db::connect_sqlite(&url).await.unwrap();
    sqlx::query(
        "UPDATE items SET created_at = '2027-01-0' || id || 'T10:00:00.000Z', \
         updated_at = '2027-02-0' || id || 'T10:00:00.000Z'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let get = async |query: &str| {
        let request = common::http().get(format!("{base}/items/ranges?{query}"));
        let answer = request.send().await.unwrap();
        assert_eq!(answer.status(), 200, "{query}");
        answer.json::<Value>().await.unwrap()
    };
    let nothing = json!({"quantity": null, "created_at": null, "updated_at": null});

    assert_eq!(
        get("").await,
        json!({
            "quantity": {"low": 0, "high": 9},
            "created_at": {"low": "2027-01-01T10:00:00.000Z", "high": "2027-01-03T10:00:00.000Z"},
            "updated_at": {"low": "2027-02-01T10:00:00.000Z", "high": "2027-02-03T10:00:00.000Z"},
        })
    );
    assert_eq!(
        get("quantity_min=1").await["quantity"],
        json!({"low": 2, "high": 9})
    );
    assert_eq!(get("q=nu").await["quantity"], json!({"low": 2, "high": 2}));
    assert_eq!(get("q=saw").await, nothing);
    assert_eq!(get("q=").await, nothing);
    assert_eq!(get("name=saw").await, nothing);
}

#[tokio::test]
async fn date_field_bounds_include_the_day() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Item, "bought", FieldType::Date).await;
    for (name, day) in [("old", "2026-12-31"), ("new", "2027-01-02")] {
        let mut draft = ItemDraft::new(name);
        draft.extra = json!({ "bought": day }).as_object().unwrap().clone();
        service.create_item(&draft).await.unwrap();
    }
    service
        .create_item(&ItemDraft::new("unknown"))
        .await
        .unwrap();

    assert_eq!(
        listed(&base, "field_min=bought%3D2027-01-02").await,
        ["new"]
    );
    assert_eq!(
        listed(&base, "field_max=bought%3D2026-12-31").await,
        ["old"]
    );
    assert_eq!(
        listed(
            &base,
            "field_min=bought%3D2026-12-31&field_max=bought%3D2027-01-02"
        )
        .await,
        ["new", "old"]
    );
}
