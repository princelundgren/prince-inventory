mod common;

use std::collections::{BTreeMap, HashSet};

use axum::body::Body;
use axum::http::{Request, header};
use common::archive::database;
use common::{HeldRequest, TEST_KEY, define, problem, serve, service};
use prince_inventory_core::{
    ArchivedFilter, EntityType, FieldDraft, FieldKey, FieldType, HomeboxFile, HomeboxImport, Item,
    ItemDraft, ItemFilter, ItemPatch, Location, LocationDraft, PageRequest, Quantity,
};
use prince_inventory_server::service::{Service, ServiceResult, reset_password};
use prince_inventory_server::{ServerOptions, build_router};
use serde_json::{Value, json};
use tower::ServiceExt;

const FILE: &str = "\
HB.import_ref,HB.url,HB.name,HB.location,HB.tags,HB.quantity,HB.description,HB.archived,\
HB.purchase_price,HB.insured,HB.serial_number,HB.field.Blade size,Mine\n\
,https://box.example/location/l2,Garage,Home,,1,Cold,false,0,false,,,\n\
,https://box.example/location/l1,Home,,,1,,false,0,false,,,\n\
r1,https://box.example/item/i1,saw,Home / Garage,power; loud,2,Sharp,false,99.5,true,'-A1,190 mm,x\n\
r2,https://box.example/item/i2,rope,Attic,Power,1,,true,0,false,,,x\n\
,,nail,,,100,,false,0,false,,,\n";

async fn import(service: &Service, csv: &str, create: bool) -> ServiceResult<HomeboxImport> {
    let file = HomeboxFile::read(csv.as_bytes()).unwrap();
    service.import_homebox(file, create).await
}

async fn refused(service: &Service, csv: &str) -> String {
    import(service, csv, true).await.unwrap_err().to_string()
}

/// All items in the order they were added, which is the order of the file.
async fn items(service: &Service) -> Vec<Item> {
    let filter = ItemFilter {
        archived: ArchivedFilter::Include,
        ..ItemFilter::default()
    };
    let listed = service.list_items(&filter, PageRequest::default());
    let mut items = listed.await.unwrap().items;
    items.reverse();
    items
}

fn path<'a>(mut location: &'a Location, all: &'a [Location]) -> String {
    let mut names = vec![location.name.clone()];
    while let Some(parent) = location.parent_id {
        location = all.iter().find(|other| other.id == parent).unwrap();
        names.insert(0, location.name.clone());
    }
    names.join("/")
}

/// The description of each location, by its path.
async fn locations(service: &Service) -> BTreeMap<String, String> {
    let all = service.list_locations(PageRequest::default());
    let all = all.await.unwrap().items;
    all.iter()
        .map(|location| (path(location, &all), location.description.clone()))
        .collect()
}

async fn field_keys(service: &Service) -> Vec<String> {
    let fields = service.list_fields(EntityType::Item).await.unwrap();
    fields
        .iter()
        .map(|field| field.key.as_str().to_owned())
        .collect()
}

fn keys(keys: &[&str]) -> Vec<FieldKey> {
    keys.iter()
        .map(|key| FieldKey::parse(key).unwrap())
        .collect()
}

#[tokio::test]
async fn items_come_with_their_locations_tags_and_new_fields() {
    let (service, _dir) = service().await;

    let imported = import(&service, FILE, true).await.unwrap();

    let expected = HomeboxImport {
        items_added: 3,
        items_skipped: 0,
        locations_added: 3,
        tags_added: 2,
        fields_added: keys(&[
            "purchase_price",
            "insured",
            "serial_number",
            "blade_size",
            "homebox_ref",
        ]),
        columns_left_out: vec!["Mine".to_owned()],
    };
    assert_eq!(imported, expected);
    let codes: HashSet<_> = items(&service)
        .await
        .into_iter()
        .map(|item| item.code.unwrap())
        .collect();
    assert_eq!(codes.len(), 3);
    let locations = locations(&service).await;
    let expected = [("Attic", ""), ("Home", ""), ("Home/Garage", "Cold")];
    assert_eq!(
        locations,
        expected
            .map(|(path, description)| (path.to_owned(), description.to_owned()))
            .into()
    );
    let items = items(&service).await;
    let names: Vec<_> = items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["saw", "rope", "nail"]);
    let saw = &items[0];
    assert_eq!((saw.quantity.get(), saw.archived), (2, false));
    assert_eq!(saw.description, "Sharp");
    let garage = service
        .get_location(saw.location_id.unwrap())
        .await
        .unwrap();
    assert_eq!(garage.name, "Garage");
    let extra = json!({
        "purchase_price": 99.5,
        "insured": true,
        "serial_number": "-A1",
        "blade_size": "190 mm",
        "homebox_ref": "i1",
    });
    assert_eq!(json!(saw.extra), extra);
    assert_eq!(json!(items[1].extra), json!({"homebox_ref": "i2"}));
    assert!(items[1].archived);
    assert_eq!(json!(items[2].extra), json!({}));
    assert_eq!(items[2].location_id, None);
    // "Power" is the tag "power".
    let rope_tags = service.item_tags(items[1].id).await.unwrap();
    assert_eq!(rope_tags[0].name, "power");
    let found = service
        .search_items("loud", &ItemFilter::default(), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(found.items[0].id, saw.id);
}

#[tokio::test]
async fn a_second_import_adds_only_rows_that_are_new_or_have_no_reference() {
    let (service, _dir) = service().await;
    import(&service, FILE, true).await.unwrap();
    let saw = items(&service).await[0].id;
    let mine = ItemPatch {
        name: Some("my saw".to_owned()),
        ..ItemPatch::default()
    };
    service.patch_item(saw, &mine).await.unwrap();
    // Homebox can give an item another import reference later.
    let later =
        FILE.replace("r1,", "r9,") + ",https://box.example/item/i3,axe,,,1,,false,0,false,,,\n";

    let imported = import(&service, &later, true).await.unwrap();

    let expected = HomeboxImport {
        items_added: 2,
        items_skipped: 2,
        locations_added: 0,
        tags_added: 0,
        fields_added: vec![],
        columns_left_out: vec!["Mine".to_owned()],
    };
    assert_eq!(imported, expected);
    let items = items(&service).await;
    let names: Vec<_> = items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["my saw", "rope", "nail", "nail", "axe"]);
}

#[tokio::test]
async fn without_new_fields_the_columns_left_out_are_named() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "serial_number", FieldType::Text).await;

    let imported = import(&service, FILE, false).await.unwrap();

    assert_eq!(imported.fields_added, keys(&["homebox_ref"]));
    assert_eq!(
        imported.columns_left_out,
        [
            "Mine",
            "HB.purchase_price",
            "HB.insured",
            "HB.field.Blade size"
        ]
    );
    let extra = json!({"serial_number": "-A1", "homebox_ref": "i1"});
    assert_eq!(json!(items(&service).await[0].extra), extra);
}

#[tokio::test]
async fn values_are_read_as_the_fields_that_are_there_say() {
    let (service, _dir) = service().await;
    let field = async |key: &str, name: &str, field_type, multi_choice, default: Option<Value>| {
        let mut draft = FieldDraft::new(name, field_type);
        if field_type == FieldType::Choice {
            draft.choices = vec!["red".to_owned(), "blue".to_owned()];
        }
        draft.multi_choice = multi_choice;
        draft.default_value = default;
        let key = FieldKey::parse(key).unwrap();
        let created = service.create_field(EntityType::Item, &key, &draft);
        created.await.unwrap();
    };
    field("volts", "Voltage", FieldType::Integer, false, None).await;
    field("colours", "Colours", FieldType::Choice, true, None).await;
    field(
        "opened",
        "Opened",
        FieldType::Boolean,
        false,
        Some(json!(false)),
    )
    .await;
    field("purchase_price", "Cost", FieldType::Text, false, None).await;

    let csv = "HB.name,HB.purchase_price,HB.field.Voltage,HB.field.Colours\n\
               saw,99.5, 12 ,red\n";
    import(&service, csv, true).await.unwrap();

    let extra = json!({
        "volts": 12,
        "colours": ["red"],
        "opened": false,
        "purchase_price": "99.5",
    });
    assert_eq!(json!(items(&service).await[0].extra), extra);
    assert_eq!(field_keys(&service).await.len(), 4);
}

#[tokio::test]
async fn a_column_without_a_value_makes_no_field() {
    let (service, _dir) = service().await;
    let csv = "HB.name,HB.purchase_price,HB.insured,HB.serial_number\nsaw,0,false,\n";

    let created = import(&service, csv, true).await.unwrap();
    let left_out = import(&service, csv, false).await.unwrap();

    assert_eq!(created.fields_added, []);
    assert_eq!(left_out.columns_left_out, [""; 0]);
}

#[tokio::test]
async fn a_default_does_not_replace_a_false_or_a_price_of_zero() {
    let (service, _dir) = service().await;
    for (key, field_type, default) in [
        ("insured", FieldType::Boolean, json!(true)),
        ("purchase_price", FieldType::Float, json!(5.5)),
        ("vendor", FieldType::Text, json!("Shop")),
    ] {
        let mut draft = FieldDraft::new(key, field_type);
        draft.default_value = Some(default);
        let key = FieldKey::parse(key).unwrap();
        let created = service.create_field(EntityType::Item, &key, &draft);
        created.await.unwrap();
    }
    let csv = "HB.name,HB.insured,HB.purchase_price,HB.purchase_from\nsaw,false,0,\n";

    import(&service, csv, false).await.unwrap();

    let extra = json!({"insured": false, "purchase_price": 0, "vendor": "Shop"});
    assert_eq!(json!(items(&service).await[0].extra), extra);
}

#[tokio::test]
async fn a_new_location_gets_the_defaults_and_only_its_own_description() {
    let (service, _dir) = service().await;
    let mut floor = FieldDraft::new("Floor", FieldType::Integer);
    floor.default_value = Some(json!(1));
    let key = FieldKey::parse("floor").unwrap();
    let created = service.create_field(EntityType::Location, &key, &floor);
    created.await.unwrap();
    let csv = "HB.name,HB.location,HB.url,HB.description\nShelf,Home,/location/1,top\n";

    import(&service, csv, false).await.unwrap();

    let all = service.list_locations(PageRequest::default());
    let all = all.await.unwrap().items;
    assert_eq!(all.len(), 2);
    for location in all {
        let own = if location.name == "Shelf" { "top" } else { "" };
        assert_eq!(location.description, own);
        assert_eq!(json!(location.extra), json!({"floor": 1}));
    }
}

#[tokio::test]
async fn a_new_field_gets_a_key_that_is_free() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "size", FieldType::Text).await;
    let long = "x".repeat(70);
    let csv = format!(
        "HB.name,HB.field.Size,HB.field.SIZE,HB.field.Größe (cm),HB.field.!,HB.field.{long},\
         HB.field.{long}y,HB.field.Homebox ref\n\
         saw,a,b,c,d,e,f,g\n"
    );

    let imported = import(&service, &csv, true).await.unwrap();

    let expected = [
        "size_2",
        "size_3",
        "gr__e__cm",
        "field",
        &"x".repeat(64),
        &format!("{}_2", "x".repeat(62)),
        "homebox_ref_2",
    ];
    assert_eq!(imported.fields_added, keys(&expected));
}

#[tokio::test]
async fn a_file_with_rows_that_do_not_fit_adds_nothing_and_names_them() {
    let (service, _dir) = service().await;
    define(&service, EntityType::Item, "volts", FieldType::Integer).await;
    let csv = "HB.name,HB.location,HB.tags,HB.quantity,HB.purchase_date,HB.field.volts,\
               HB.serial_number,HB.field.Serial number,HB.field.New\n\
               saw,Home,power,1,2026-01-31,12,a,,x\n\
               drill,Home,power,1.5,,,,,\n\
               axe,Home,power,1,31/01/2026,,,,\n\
               rope,Home,power,1,,12 V,,,\n\
               lamp,Home,power,1,,,a,b,\n";

    let refused = refused(&service, csv).await;

    assert_eq!(
        refused,
        "4 rows do not fit: \
         line 3: HB.quantity must be a whole number that is not negative; \
         line 4: field 'purchase_date' must be a calendar date as YYYY-MM-DD; \
         line 5: field 'volts' must be a whole number that fits in 64 signed bits; \
         line 6: two columns have a value for field 'serial_number'"
    );
    assert_eq!(items(&service).await, []);
    assert_eq!(locations(&service).await.len(), 0);
    let tags = service.list_tags(PageRequest::default()).await.unwrap();
    assert_eq!(tags.total, 0);
    assert_eq!(field_keys(&service).await, ["volts"]);
}

#[tokio::test]
async fn references_need_a_text_field_and_all_fields_must_fit() {
    let (service, dir) = service().await;
    define(
        &service,
        EntityType::Item,
        "homebox_ref",
        FieldType::Integer,
    )
    .await;
    let refused_type = refused(&service, FILE).await;
    assert!(refused_type.contains("'homebox_ref' must be a text field"));

    sqlx::raw_sql(
        "DELETE FROM extra_field_definitions; \
         WITH RECURSIVE n (id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM n WHERE id < 99) \
         INSERT INTO extra_field_definitions (entity_type, key, name, field_type) \
         SELECT 'item', 'f' || id, 'f' || id, 'text' FROM n;",
    )
    .execute(&database(&dir).await)
    .await
    .unwrap();
    let too_many = refused(&service, FILE).await;
    assert_eq!(too_many, "an entity type can have at most 100 fields");
    let file = "HB.name,HB.import_ref\nsaw,r\n";
    assert_eq!(import(&service, file, false).await.unwrap().items_added, 1);
}

#[tokio::test]
async fn a_location_that_is_there_stays_as_it_is_and_the_oldest_of_two_is_used() {
    let (service, _dir) = service().await;
    let mut home = LocationDraft::new("Home");
    home.description = "mine".to_owned();
    let first = service.create_location(&home).await.unwrap();
    service.create_location(&home).await.unwrap();
    let csv = "HB.name,HB.location,HB.url,HB.description\n\
               Home,,/location/1,theirs\n\
               saw,Home,,\n";

    let imported = import(&service, csv, false).await.unwrap();

    assert_eq!(imported.locations_added, 0);
    assert_eq!(items(&service).await[0].location_id, Some(first.id));
    let home = service.get_location(first.id).await.unwrap();
    assert_eq!(home.description, "mine");
}

#[tokio::test]
async fn ids_go_on_after_a_deleted_item_and_records_added_later() {
    let (service, _dir) = service().await;
    let gone = service.create_item(&ItemDraft::new("gone")).await.unwrap();
    service.delete_item(gone.id).await.unwrap();

    import(&service, "HB.name,HB.tags\nsaw,a;b\n", false)
        .await
        .unwrap();
    let mut later = ItemDraft::new("later");
    later.quantity = Quantity::ONE;
    service.create_item(&later).await.unwrap();

    let ids: Vec<i64> = items(&service).await.iter().map(|item| item.id.0).collect();
    assert_eq!(ids, [2, 3]);
}

#[tokio::test]
async fn defaults_cannot_make_a_small_file_store_any_amount() {
    let (service, _dir) = service().await;
    for entity in [EntityType::Item, EntityType::Location] {
        for number in 0..8 {
            let key = FieldKey::parse(&format!("f{number}")).unwrap();
            let mut draft = FieldDraft::new(key.as_str(), FieldType::Text);
            draft.default_value = Some(json!("x".repeat(4000)));
            service.create_field(entity, &key, &draft).await.unwrap();
        }
    }
    // A record has 32 KB, so 1,100 of them are over the limit.
    let items = format!("HB.name\n{}", "x\n".repeat(1100));
    let places: String = (0..1100).map(|n| format!("{n},/location/{n}\n")).collect();
    let places = format!("HB.name,HB.url\n{places}");

    for csv in [items, places] {
        let refused = refused(&service, &csv).await;

        assert!(refused.contains("take more than 32 MiB"), "{refused}");
    }
    assert_eq!(locations(&service).await.len(), 0);
}

async fn post(base: &str, query: &str, content_type: &str, body: String) -> reqwest::Response {
    let request = common::http().post(format!("{base}/import/homebox{query}"));
    let request = request.header("content-type", content_type).body(body);
    request.send().await.unwrap()
}

#[tokio::test]
async fn a_file_is_imported_over_http() {
    let (base, service, _dir) = serve().await;

    let answer = post(&base, "", "text/csv; charset=utf-8", FILE.into()).await;

    assert_eq!(answer.status(), 200);
    let imported: HomeboxImport = answer.json().await.unwrap();
    assert_eq!((imported.items_added, imported.fields_added.len()), (3, 5));
    let again = post(&base, "", "text/csv", FILE.into()).await;
    let again: HomeboxImport = again.json().await.unwrap();
    assert_eq!((again.items_added, again.items_skipped), (1, 2));
    assert_eq!(items(&service).await.len(), 4);

    let (base, _service, _dir) = serve().await;
    let without = post(&base, "?create_fields=false", "text/csv", FILE.into()).await;
    let without: HomeboxImport = without.json().await.unwrap();
    assert_eq!(without.fields_added.len(), 1);
}

#[tokio::test]
async fn a_request_that_is_no_homebox_file_is_refused() {
    let (base, _service, _dir) = serve().await;
    let large = "x".repeat(16 * 1024 * 1024 + 1);
    for (query, content_type, body, status, code) in [
        (
            "",
            "text/plain",
            FILE.to_owned(),
            415,
            "unsupported_media_type",
        ),
        (
            "?create=1",
            "text/csv",
            FILE.to_owned(),
            400,
            "invalid_request",
        ),
        ("", "text/csv", large, 413, "payload_too_large"),
        (
            "",
            "text/csv",
            "name\nsaw\n".to_owned(),
            422,
            "invalid_homebox_file",
        ),
        (
            "",
            "text/csv",
            "HB.name\n \n".to_owned(),
            422,
            "invalid_homebox_file",
        ),
    ] {
        problem(post(&base, query, content_type, body).await, status, code).await;
    }
}

#[tokio::test]
async fn a_file_of_unknown_size_is_limited_as_well() {
    let (service, _dir) = service().await;
    let request = Request::post("/api/v1/import/homebox")
        .header(header::HOST, "localhost")
        .header(header::AUTHORIZATION, format!("Bearer {TEST_KEY}"))
        .header(header::CONTENT_TYPE, "text/csv")
        .body(Body::from(vec![b'x'; 16 * 1024 * 1024 + 1]))
        .unwrap();

    let router = build_router(service, ServerOptions::default());

    assert_eq!(router.oneshot(request).await.unwrap().status(), 413);
}

#[tokio::test]
async fn a_file_whose_session_was_reset_while_it_arrived_is_not_imported() {
    let (base, service, dir) = serve().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();
    let head = format!("Cookie: pinv_session={session}\r\nContent-Type: text/csv\r\n");
    let held = HeldRequest::open(&base, "POST", "import/homebox", &head, FILE).await;

    let pool = database(&dir).await;
    reset_password(&pool, None, "a new admin password")
        .await
        .unwrap();

    assert_eq!(held.send_body().await, "HTTP/1.1 401 Unauthorized");
    assert_eq!(items(&service).await, []);
}

#[tokio::test]
async fn no_other_import_runs_while_one_arrives() {
    let (base, _service, _dir) = serve().await;
    let head = format!("Authorization: Bearer {TEST_KEY}\r\nContent-Type: text/csv\r\n");
    let held = HeldRequest::open(&base, "POST", "import/homebox", &head, "HB.name\n").await;

    problem(post(&base, "", "text/csv", FILE.into()).await, 503, "busy").await;

    assert_eq!(held.send_body().await, "HTTP/1.1 200 OK");
    assert_eq!(post(&base, "", "text/csv", FILE.into()).await.status(), 200);
}
