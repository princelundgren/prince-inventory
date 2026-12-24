mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use cli::{Pinv, json_of};
use common::{define, serve};
use prince_inventory_core::{EntityType, FieldType, LocationDraft, LocationId};
use prince_inventory_server::service::Service;
use serde_json::{Value, json};
use tempfile::TempDir;

/// `pinv` against a fresh server with a text field `room` for locations.
async fn inventory() -> (Pinv, Service, TempDir) {
    let (base, service, dir) = serve().await;
    define(&service, EntityType::Location, "room", FieldType::Text).await;
    let pinv = Pinv::new(base.strip_suffix("/api/v1").unwrap());
    (pinv, service, dir)
}

/// Adds a location in `parent` directly, and returns its ID.
async fn place(service: &Service, name: &str, parent: Option<i64>) -> i64 {
    let mut draft = LocationDraft::new(name);
    draft.parent_id = parent.map(LocationId);
    service.create_location(&draft).await.unwrap().id.0
}

#[tokio::test]
async fn the_tree_shows_nesting() {
    let (pinv, service, _dir) = inventory().await;
    let empty = pinv.run(&["location", "tree"]).await;
    let house = place(&service, "House", None).await;
    let garage = place(&service, "Garage", Some(house)).await;
    place(&service, "Shelf", Some(garage)).await;
    place(&service, "Attic", Some(house)).await;
    place(&service, "Boat", None).await;

    let tree = pinv.run(&["location", "tree"]).await;
    let json = json_of(&pinv, &["location", "tree"]).await;

    assert_eq!((empty.code, empty.stdout.as_str()), (Some(0), ""));
    assert_eq!(
        tree.stdout,
        "Boat (#5)\nHouse (#1)\n  Attic (#4)\n  Garage (#2)\n    Shelf (#3)\n"
    );
    assert_eq!(json[1]["children"][1]["children"][0]["name"], "Shelf");
}

#[tokio::test]
async fn a_location_is_added_listed_and_shown() {
    let (pinv, service, _dir) = inventory().await;
    place(&service, "House", None).await;

    let added = json_of(
        &pinv,
        &[
            "location",
            "add",
            "--name",
            "Garage",
            "--parent-id",
            "1",
            "--description",
            "Cold",
            "--set",
            "room=G1",
        ],
    )
    .await;
    let shown = pinv.run(&["location", "get", "2"]).await;
    let list = pinv.run(&["location", "list", "--offset", "1"]).await;

    assert_eq!(
        (&added["parent_id"], &added["extra"]),
        (&json!(1), &json!({"room": "G1"}))
    );
    assert_eq!(json_of(&pinv, &["location", "get", "2"]).await, added);
    assert!(
        shown.stdout.starts_with("#2 Garage\nparent: #1\ncreated: "),
        "{}",
        shown.stdout
    );
    assert!(
        shown
            .stdout
            .ends_with("\nfields:\n  room: G1\ndescription:\n  Cold\n"),
        "{}",
        shown.stdout
    );
    assert_eq!(list.stdout, "#2 Garage\n");
}

#[tokio::test]
async fn a_location_that_cannot_be_added_is_not() {
    let (pinv, _service, _dir) = inventory().await;

    for (options, exit) in [
        (&["--name", " "][..], 2),
        (&["--name", "Box", "--set", "colour=red"], 2),
        (&["--name", "Box", "--parent-id", "9"], 3),
        (&["--name", "Box", "--parent-id", "9", "--dry-run"], 3),
    ] {
        let run = pinv.run(&[&["location", "add"], options].concat()).await;

        assert_eq!(run.code, Some(exit), "{options:?}: {}", run.stderr);
    }
    let planned = pinv
        .run(&["location", "add", "--name", "Box", "--dry-run", "--json"])
        .await;
    let plan: Value = serde_json::from_str(&planned.stdout).unwrap();
    assert_eq!(plan["requests"][0]["path"], "/api/v1/locations");
    assert_eq!(json_of(&pinv, &["location", "list"]).await["total"], 0);
}

#[tokio::test]
async fn stored_escape_sequences_are_not_printed_raw() {
    const RAW: [char; 4] = ['\u{1b}', '\u{9b}', '\u{202e}', '\r'];
    let (pinv, service, _dir) = inventory().await;
    let stored = "a\u{1b}[2J\u{9b}\u{202e}\rb";
    let mut draft = LocationDraft::new(stored);
    draft.description = stored.to_owned();
    draft.extra.insert("room".to_owned(), json!(stored));
    service.create_location(&draft).await.unwrap();

    for command in [
        &["location", "get", "1"][..],
        &["location", "list"],
        &["location", "tree"],
    ] {
        for json in [&[][..], &["--json"]] {
            let run = pinv.run(&[command, json].concat()).await;

            assert_eq!(run.code, Some(0), "{command:?}");
            assert!(!run.stdout.contains(RAW), "{command:?}: {:?}", run.stdout);
        }
    }
}
