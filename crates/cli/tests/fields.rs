mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};

use axum::http::{Method, Uri};
use axum::response::IntoResponse;
use axum::{Json, Router};
use cli::{Pinv, json_of, send_plan};
use common::{define, serve};
use prince_inventory_core::{EntityType, FieldDraft, FieldKey, FieldType, ItemDraft};
use prince_inventory_server::service::Service;
use serde_json::{Value, json};
use tempfile::TempDir;

/// `pinv` against a fresh server.
async fn inventory() -> (Pinv, Service, TempDir) {
    let (base, service, dir) = serve().await;
    let pinv = Pinv::new(base.strip_suffix("/api/v1").unwrap());
    (pinv, service, dir)
}

#[tokio::test]
async fn fields_of_both_types_are_listed_items_first() {
    let (pinv, service, _dir) = inventory().await;
    define(&service, EntityType::Location, "aisle", FieldType::Text).await;
    define(&service, EntityType::Item, "vendor", FieldType::Text).await;
    let mut colour = FieldDraft::new("Colour", FieldType::Choice);
    colour.choices = vec!["red".to_owned(), "blue".to_owned()];
    colour.multi_choice = true;
    colour.default_value = Some(json!(["red"]));
    let key = FieldKey::parse("colour").unwrap();
    service
        .create_field(EntityType::Item, &key, &colour)
        .await
        .unwrap();

    let all = pinv.run(&["field", "list"]).await;
    let locations = pinv.run(&["field", "list", "location"]).await;
    let json = json_of(&pinv, &["field", "list"]).await;

    assert_eq!(
        all.stdout,
        "item colour: Colour (choice, choices red | blue, several at once, default [\"red\"])\n\
         item vendor: vendor (text)\n\
         location aisle: aisle (text)\n"
    );
    assert_eq!(locations.stdout, "location aisle: aisle (text)\n");
    assert_eq!(json.as_array().unwrap().len(), 3);
    assert_eq!(json[2]["entity_type"], "location");
}

#[tokio::test]
async fn a_preset_adds_its_fields() {
    let (pinv, _service, _dir) = inventory().await;

    let planned = pinv
        .run(&["field", "preset", "consumables", "--dry-run", "--json"])
        .await;
    let before = json_of(&pinv, &["field", "list"]).await;
    let added = json_of(&pinv, &["field", "preset", "consumables"]).await;

    let plan: Value = serde_json::from_str(&planned.stdout).unwrap();
    assert_eq!(
        plan["requests"],
        json!([{"method": "POST", "path": "/api/v1/fields/presets",
            "body": {"preset": "consumables"}}])
    );
    assert_eq!(before, json!([]));
    assert_eq!(added.as_array().unwrap().len(), 4);
    assert_eq!(json_of(&pinv, &["field", "list", "item"]).await, added);
}

#[tokio::test]
async fn stored_escape_sequences_are_not_printed_raw() {
    const RAW: [char; 4] = ['\u{1b}', '\u{9b}', '\u{202e}', '\r'];
    let (pinv, service, _dir) = inventory().await;
    let stored = "a\u{1b}[2J\u{9b}\u{202e}\rb";
    let mut choice = FieldDraft::new(stored, FieldType::Choice);
    choice.choices = vec![stored.to_owned()];
    choice.default_value = Some(json!(stored));
    let mut number = FieldDraft::new("Number", FieldType::Integer);
    number.unit = Some(stored.to_owned());
    for (key, field) in [("choice", choice), ("number", number)] {
        let key = FieldKey::parse(key).unwrap();
        service
            .create_field(EntityType::Item, &key, &field)
            .await
            .unwrap();
    }

    for json in [&[][..], &["--json"]] {
        let run = pinv.run(&[&["field", "list"], json].concat()).await;

        assert_eq!(run.code, Some(0));
        assert!(!run.stdout.contains(RAW), "{:?}", run.stdout);
    }
}

/// The field `key` of items, as stored.
async fn item_field(service: &Service, key: &str) -> FieldDraft {
    let key = FieldKey::parse(key).unwrap();
    let definition = service.get_field(EntityType::Item, &key).await.unwrap();
    definition.field
}

const ADD_WEIGHT: &[&str] = &[
    "field",
    "add",
    "item",
    "weight",
    "--name",
    "Weight",
    "--field-type",
    "integer",
    "--unit",
    "g",
    "--default-value",
    "-5",
    "--sort-order",
    "-1",
];

#[tokio::test]
async fn a_default_is_read_as_the_fields_type() {
    let (pinv, service, _dir) = inventory().await;

    json_of(&pinv, ADD_WEIGHT).await;
    json_of(
        &pinv,
        &[
            "field",
            "add",
            "item",
            "ports",
            "--name",
            "Ports",
            "--field-type",
            "choice",
            "--choice",
            "usb",
            "--choice",
            "hdmi",
            "--multi-choice",
            "true",
            "--default-value",
            "hdmi",
            "--default-value",
            "usb",
        ],
    )
    .await;

    let weight = item_field(&service, "weight").await;
    assert_eq!(
        (weight.default_value, weight.sort_order),
        (Some(json!(-5)), -1)
    );
    let ports = item_field(&service, "ports").await;
    assert_eq!(ports.default_value, Some(json!(["hdmi", "usb"])));
}

#[tokio::test]
async fn editing_keeps_what_was_not_given() {
    let (pinv, service, _dir) = inventory().await;
    json_of(&pinv, ADD_WEIGHT).await;
    let before = item_field(&service, "weight").await;

    let shown = pinv
        .run(&["field", "edit", "item", "weight", "--name", "Mass"])
        .await;

    assert_eq!(
        shown.stdout,
        "item weight: Mass (integer, unit g, default -5)\n"
    );
    let mut renamed = before;
    renamed.name = "Mass".to_owned();
    assert_eq!(item_field(&service, "weight").await, renamed);
}

#[tokio::test]
async fn new_choices_replace_the_stored_ones() {
    let (pinv, service, _dir) = inventory().await;
    let edit = |name, choice| {
        [
            "field",
            name,
            "item",
            "size",
            "--choice",
            choice,
            "--multi-choice",
            "true",
        ]
    };
    let add = [
        &edit("add", "small")[..],
        &["--name", "Size", "--field-type", "choice"],
    ]
    .concat();
    json_of(&pinv, &add).await;

    let edited = [&edit("edit", "large")[..], &["--default-value", "large"]].concat();
    json_of(&pinv, &edited).await;

    let size = item_field(&service, "size").await;
    assert_eq!(size.choices, ["large"]);
    assert_eq!(size.default_value, Some(json!(["large"])));
}

#[tokio::test]
async fn a_unit_and_a_default_can_be_cleared() {
    let (pinv, service, _dir) = inventory().await;
    json_of(&pinv, ADD_WEIGHT).await;

    json_of(
        &pinv,
        &[
            "field",
            "edit",
            "item",
            "weight",
            "--no-unit",
            "--no-default",
        ],
    )
    .await;

    let cleared = item_field(&service, "weight").await;
    assert_eq!((cleared.unit, cleared.default_value), (None, None));
}

#[tokio::test]
async fn a_field_that_cannot_be_written_is_refused() {
    let (pinv, service, _dir) = inventory().await;
    define(&service, EntityType::Item, "note", FieldType::Text).await;

    for (command, exit) in [
        (&["list", "--dry-run"][..], 2),
        (
            &["add", "item", "No", "--name", "x", "--field-type", "text"],
            2,
        ),
        (
            &["add", "item", "n", "--name", "x", "--field-type", "word"],
            2,
        ),
        (
            &[
                "add",
                "item",
                "n",
                "--name",
                "x",
                "--field-type",
                "choice",
                "--dry-run",
            ],
            2,
        ),
        (
            &[
                "add",
                "item",
                "n",
                "--name",
                "x",
                "--field-type",
                "text",
                "--default-value",
                "a",
                "--default-value",
                "b",
            ],
            2,
        ),
        (&["edit", "item", "note"], 2),
        (&["edit", "item", "note", "--unit", "g", "--no-unit"], 2),
        (&["edit", "item", "note", "--unit", "g", "--dry-run"], 2),
        (&["edit", "item", "missing", "--name", "x", "--dry-run"], 3),
    ] {
        let run = pinv.run(&[&["field"], command].concat()).await;

        assert_eq!(run.code, Some(exit), "{command:?}: {}", run.stderr);
    }
    assert_eq!(
        json_of(&pinv, &["field", "list"])
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// Adds a text field `note` to items, and an item that has a value for it.
async fn used_field(service: &Service) {
    define(service, EntityType::Item, "note", FieldType::Text).await;
    let mut draft = ItemDraft::new("Drill");
    draft.extra.insert("note".to_owned(), json!("new"));
    service.create_item(&draft).await.unwrap();
}

#[tokio::test]
async fn a_field_in_use_needs_discard_values() {
    let (pinv, service, _dir) = inventory().await;
    used_field(&service).await;
    let delete = ["field", "delete", "item", "note"];

    let asked = pinv.run(&delete).await;
    let refused = pinv
        .run(&[&delete[..], &["--yes", "--json"]].concat())
        .await;
    let unknown = pinv
        .run(&["field", "delete", "location", "note", "--dry-run"])
        .await;

    assert_eq!((asked.code, refused.code), (Some(2), Some(1)));
    assert_eq!(unknown.code, Some(3));
    let error: Value = serde_json::from_str(&refused.stderr).unwrap();
    assert!(error["detail"].as_str().unwrap().contains('1'), "{error}");
    assert_eq!(item_field(&service, "note").await.name, "note");
}

#[tokio::test]
async fn deleting_reports_how_many_values_went() {
    let (pinv, service, _dir) = inventory().await;
    used_field(&service).await;
    define(&service, EntityType::Item, "spare", FieldType::Text).await;

    let used = json_of(
        &pinv,
        &[
            "field",
            "delete",
            "item",
            "note",
            "--discard-values",
            "--yes",
        ],
    )
    .await;
    let unused = pinv
        .run(&["field", "delete", "item", "spare", "--yes"])
        .await;

    assert_eq!(used, json!({"deleted": "note", "discarded": 1}));
    assert_eq!(
        unused.stdout,
        "deleted item field spare (values discarded: 0)\n"
    );
    assert_eq!(json_of(&pinv, &["field", "list"]).await, json!([]));
}

/// Runs `command` for real on one server, and sends what it plans to the other.
async fn both_ways(planned: &Pinv, root: &str, real: &Pinv, command: &[&str]) {
    let plan = json_of(planned, &[command, &["--dry-run"]].concat()).await;
    send_plan(root, &plan).await;
    json_of(real, &[command, &["--yes"]].concat()).await;

    let list = ["field", "list"];
    assert_eq!(
        json_of(planned, &list).await,
        json_of(real, &list).await,
        "{command:?}"
    );
}

#[tokio::test]
async fn the_planned_requests_are_the_ones_sent() {
    let (base, service, _dir) = serve().await;
    let root = base.strip_suffix("/api/v1").unwrap();
    let planned = Pinv::new(root);
    let (real, real_service, _real_dir) = inventory().await;

    for command in [
        ADD_WEIGHT,
        &[
            "field",
            "edit",
            "item",
            "weight",
            "--name",
            "Mass",
            "--no-unit",
        ],
        &["field", "preset", "purchases"],
        &["field", "delete", "item", "vendor"],
    ] {
        both_ways(&planned, root, &real, command).await;
    }
    for service in [&service, &real_service] {
        used_field(service).await;
    }
    // Refused by the server if the query were lost, as an item has a value.
    let delete = ["field", "delete", "item", "note", "--discard-values"];
    both_ways(&planned, root, &real, &delete).await;
}

/// A server that has a text field under any key, and notes each deletion it is sent.
async fn noting_deletions() -> (String, Arc<Mutex<Vec<String>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let noted = sent.clone();
    let field = json!({"entity_type": "item", "key": "note", "name": "Note",
        "field_type": "text", "unit": null, "default_value": null, "choices": [],
        "multi_choice": false, "sort_order": 0});
    let router = Router::new().fallback(async move |method: Method, uri: Uri| {
        if method == Method::DELETE {
            noted.lock().unwrap().push(uri.to_string());
            return Json(json!({"discarded": 0})).into_response();
        }
        Json(field).into_response()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (url, sent)
}

#[tokio::test]
async fn the_planned_delete_is_the_one_sent() {
    let (url, sent) = noting_deletions().await;
    let pinv = Pinv::new(&url);
    let mut planned = Vec::new();

    for options in [&[][..], &["--discard-values"]] {
        let command = [&["field", "delete", "item", "note"], options].concat();
        let plan = json_of(&pinv, &[&command[..], &["--dry-run"]].concat()).await;
        planned.push(plan["requests"][0]["path"].as_str().unwrap().to_owned());
        json_of(&pinv, &[&command[..], &["--yes"]].concat()).await;
    }

    assert_eq!(*sent.lock().unwrap(), planned);
}

#[tokio::test]
async fn a_new_field_goes_after_the_last_unless_given_a_place() {
    let (pinv, service, _dir) = inventory().await;
    let add = |key| {
        [
            "field",
            "add",
            "item",
            key,
            "--name",
            "New",
            "--field-type",
            "text",
        ]
    };
    json_of(&pinv, &add("first")).await;
    let mut late = FieldDraft::new("Late", FieldType::Text);
    late.sort_order = 7;
    let key = FieldKey::parse("late").unwrap();
    service
        .create_field(EntityType::Item, &key, &late)
        .await
        .unwrap();

    let plan = json_of(&pinv, &[&add("last")[..], &["--dry-run"]].concat()).await;
    json_of(&pinv, &add("last")).await;
    json_of(
        &pinv,
        &[&add("placed")[..], &["--sort-order", "0"]].concat(),
    )
    .await;

    assert_eq!(item_field(&service, "first").await.sort_order, 0);
    assert_eq!(plan["requests"][0]["body"]["sort_order"], 8);
    assert_eq!(item_field(&service, "last").await.sort_order, 8);
    assert_eq!(item_field(&service, "placed").await.sort_order, 0);
}
