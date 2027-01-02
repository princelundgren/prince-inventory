mod common;

use common::archive::{database, inventory, read, temporary_files};
use common::{define, service};
use prince_inventory_core::{
    EntityType, FieldDraft, FieldKey, FieldType, ItemDraft, ItemId, LocationDraft, Quantity,
};
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, ServiceError};
use serde_json::json;

async fn export(service: &Service) -> String {
    let content = read(service.export_csv().await.unwrap()).await;
    String::from_utf8(content).unwrap()
}

/// The rows after the header.
fn rows(csv: &str) -> Vec<Vec<String>> {
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    let rows = reader.records().map(|row| row.unwrap());
    rows.map(|row| row.iter().map(str::to_owned).collect())
        .collect()
}

#[tokio::test]
async fn an_item_is_a_row_with_its_location_tags_and_field_values() {
    let (service, dir) = inventory().await;
    let change = serde_json::from_value(json!({"picture": "cordless-drill"})).unwrap();
    let drill = service.patch_item(ItemId(1), &change).await.unwrap();

    let export = service.export_csv().await.unwrap();

    assert_eq!(temporary_files(&dir), 1);
    let csv = String::from_utf8(read(export).await).unwrap();
    assert_eq!(temporary_files(&dir), 0);
    let expected = format!(
        "\u{feff}id,name,description,quantity,location,tags,archived,created_at,updated_at,\
         picture,field.serial\r\n\
         1,drill,,1,Garage / Shelf,power; Åsa's,false,{},{},cordless-drill,A-1\r\n",
        drill.created_at, drill.updated_at
    );
    assert_eq!(csv, expected);
}

#[tokio::test]
async fn every_type_of_field_has_a_column_in_display_order() {
    let (service, _dir) = service().await;
    for (key, field_type) in [
        ("note", FieldType::Text),
        ("offset", FieldType::Integer),
        ("volts", FieldType::Float),
        ("opened", FieldType::Boolean),
        ("bought", FieldType::Date),
        ("manual", FieldType::Url),
    ] {
        define(&service, EntityType::Item, key, field_type).await;
    }
    for (key, multi_choice) in [("ports", true), ("plug", false)] {
        let mut draft = FieldDraft::new(key, FieldType::Choice);
        draft.choices = vec!["USB".to_owned(), "=HDMI".to_owned()];
        draft.multi_choice = multi_choice;
        draft.sort_order = -1;
        let key = FieldKey::parse(key).unwrap();
        let created = service.create_field(EntityType::Item, &key, &draft);
        created.await.unwrap();
    }
    let mut full = ItemDraft::new("=SUM(A1), \"x\"");
    full.description = "two\nlines".to_owned();
    full.quantity = Quantity::new(3).unwrap();
    full.archived = true;
    full.extra = json!({
        "note": "-5",
        "offset": -5,
        "volts": 3.5,
        "opened": false,
        "bought": "2026-01-31",
        "manual": "https://example.com/m",
        "ports": ["=HDMI", "USB"],
        "plug": "=HDMI",
    })
    .as_object()
    .unwrap()
    .clone();
    service.create_item(&full).await.unwrap();
    service.create_item(&ItemDraft::new("bare")).await.unwrap();

    let csv = export(&service).await;

    let header = csv.lines().next().unwrap();
    let custom = "updated_at,picture,field.plug,field.ports,field.bought,field.manual,field.note,\
                  field.offset,field.opened,field.volts";
    assert!(header.ends_with(custom), "{header}");
    let rows = rows(&csv);
    assert_eq!(
        rows[0][..7],
        ["1", "'=SUM(A1), \"x\"", "two\nlines", "3", "", "", "true"]
    );
    assert_eq!(
        rows[0][10..],
        [
            "'=HDMI",
            "'=HDMI; USB",
            "2026-01-31",
            "https://example.com/m",
            "'-5",
            "-5",
            "false",
            "3.5"
        ]
    );
    assert_eq!(rows[1][..7], ["2", "bare", "", "1", "", "", "false"]);
    assert_eq!(rows[1][10..], [""; 8]);
}

#[tokio::test]
async fn a_text_that_could_be_a_formula_is_protected_in_every_column() {
    let (service, _dir) = service().await;
    let location = LocationDraft::new("=location");
    let location = service.create_location(&location).await.unwrap();
    let mut item = ItemDraft::new("=name");
    item.description = "=description".to_owned();
    item.location_id = Some(location.id);
    let item = service.create_item(&item).await.unwrap();
    // Created against the order of their names, which the column has.
    for name in ["b", "=a"] {
        let tag = service.create_tag(name).await.unwrap();
        service.add_item_tag(item.id, tag.id).await.unwrap();
    }

    let rows = rows(&export(&service).await);

    assert_eq!(
        rows[0][1..6],
        ["'=name", "'=description", "1", "'=location", "'=a; b"]
    );
}

#[tokio::test]
async fn an_inventory_without_items_has_only_the_header() {
    let (service, _dir) = service().await;

    assert_eq!(export(&service).await.lines().count(), 1);
}

#[tokio::test]
async fn more_items_than_one_page_are_all_written() {
    let (service, dir) = service().await;
    let pool = database(&dir).await;
    sqlx::raw_sql(
        "WITH RECURSIVE n (id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM n WHERE id < 1201) \
         INSERT INTO items (name) SELECT 'screw ' || id FROM n; \
         DELETE FROM items WHERE id BETWEEN 400 AND 700;",
    )
    .execute(&pool)
    .await
    .unwrap();
    // Gives the rows written here their codes, as at a start of the server.
    db::migrate(&pool).await.unwrap();

    let rows = rows(&export(&service).await);

    let ids: Vec<i64> = rows.iter().map(|row| row[0].parse().unwrap()).collect();
    assert_eq!(ids, (1..400).chain(701..1202).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_location_as_deep_as_they_go_is_written() {
    let (service, _dir) = service().await;
    let mut parent = None;
    for depth in 1..=32 {
        let mut location = LocationDraft::new(depth.to_string());
        location.parent_id = parent;
        parent = Some(service.create_location(&location).await.unwrap().id);
    }
    let mut item = ItemDraft::new("deep");
    item.location_id = parent;
    service.create_item(&item).await.unwrap();

    let rows = rows(&export(&service).await);

    let path: Vec<String> = (1..=32).map(|depth: i32| depth.to_string()).collect();
    assert_eq!(rows[0][4], path.join(" / "));
}

#[tokio::test]
async fn a_record_that_cannot_be_read_is_named() {
    for (damage, record) in [
        (
            "UPDATE items SET name = CAST(X'ff' AS TEXT) WHERE id = 1",
            "item 1",
        ),
        (
            "UPDATE locations SET name = CAST(X'ff' AS TEXT) WHERE id = 1",
            "location 1",
        ),
        (
            "UPDATE tags SET name = CAST(X'ff' AS TEXT) WHERE id = 1",
            "tag 1",
        ),
        (
            "UPDATE locations SET parent_id = 9 WHERE id = 1",
            "location 1",
        ),
        (
            "UPDATE locations SET parent_id = 1 WHERE id = 2",
            "location 1",
        ),
        (
            "UPDATE extra_field_definitions SET key = 'A b' WHERE entity_type = 'item'",
            "item field 'A b'",
        ),
    ] {
        let (service, dir) = inventory().await;
        let damage = format!("PRAGMA foreign_keys = OFF; {damage}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(damage))
            .execute(&database(&dir).await)
            .await
            .unwrap();

        let refused = service.export_csv().await.unwrap_err();

        let ServiceError::DamagedData(error) = refused else {
            panic!("{record}: {refused}");
        };
        assert_eq!(error.record, record);
        assert_eq!(temporary_files(&dir), 0);
    }
}
