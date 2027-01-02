mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::{Json, Router};
use cli::{Pinv, json_of, send_plan};
use common::{define, serve};
use prince_inventory_core::{
    EntityType, FieldType, ItemDraft, LocationDraft, LocationId, MAX_EXTRA_BYTES,
};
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
        shown
            .stdout
            .starts_with("#2 Garage\nparent: House (#1)\ncreated: "),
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

#[tokio::test]
async fn an_edit_changes_only_what_it_names() {
    let (pinv, _service, _dir) = inventory().await;
    let added = json_of(
        &pinv,
        &["location", "add", "--name", "Box", "--set", "room=G1"],
    )
    .await;

    let renamed = json_of(&pinv, &["location", "edit", "1", "--name", "Crate"]).await;
    let cleared = json_of(&pinv, &["location", "edit", "1", "--unset", "room"]).await;

    assert_eq!(
        (&renamed["name"], &renamed["extra"]),
        (&json!("Crate"), &added["extra"])
    );
    assert_eq!(
        (&cleared["name"], &cleared["extra"]),
        (&json!("Crate"), &json!({}))
    );
}

#[tokio::test]
async fn an_edit_or_move_that_cannot_be_made_is_refused() {
    let (pinv, service, _dir) = inventory().await;
    place(&service, "Box", None).await;

    for (command, exit) in [
        (&["edit", "1"][..], 2),
        (&["edit", "1", "--name", " "], 2),
        (&["edit", "2", "--name", "Crate", "--dry-run"], 3),
        (&["move", "1"], 2),
        (&["move", "1", "--to", "1", "--top-level"], 2),
        (&["move", "2", "--top-level", "--dry-run"], 3),
        (&["move", "1", "--to", "9", "--dry-run"], 3),
    ] {
        let run = pinv.run(&[&["location"], command].concat()).await;

        assert_eq!(run.code, Some(exit), "{command:?}: {}", run.stderr);
    }
}

#[tokio::test]
async fn fields_that_are_too_large_together_are_refused() {
    let (pinv, service, _dir) = inventory().await;
    place(&service, "Box", None).await;
    let value = "x".repeat(4000);
    let mut set = Vec::new();
    for number in 0..=MAX_EXTRA_BYTES / value.len() {
        let key = format!("text{number}");
        define(&service, EntityType::Location, &key, FieldType::Text).await;
        set.extend(["--set".to_owned(), format!("{key}={value}")]);
    }
    let set: Vec<&str> = set.iter().map(String::as_str).collect();

    for command in [
        &["location", "add", "--name", "Crate"][..],
        &["location", "edit", "1"],
    ] {
        let run = pinv.run(&[command, &set, &["--dry-run"]].concat()).await;

        assert_eq!(run.code, Some(2), "{command:?}");
        assert!(
            run.stderr.contains("exceeds maximum size"),
            "{}",
            run.stderr
        );
    }
}

#[tokio::test]
async fn moving_to_the_top_level_clears_the_parent() {
    let (pinv, service, _dir) = inventory().await;
    let house = place(&service, "House", None).await;
    place(&service, "Box", Some(house)).await;

    let out = json_of(&pinv, &["location", "move", "2", "--top-level"]).await;
    let back = json_of(&pinv, &["location", "move", "2", "--to", "1"]).await;

    assert_eq!(out["parent_id"], Value::Null);
    assert_eq!(back["parent_id"], 1);
}

/// Adds an item in the location directly.
async fn stow(service: &Service, location: i64) {
    let mut draft = ItemDraft::new("Drill");
    draft.location_id = Some(LocationId(location));
    service.create_item(&draft).await.unwrap();
}

#[tokio::test]
async fn a_location_with_contents_is_not_deleted_by_yes_alone() {
    let (pinv, service, _dir) = inventory().await;
    let house = place(&service, "House", None).await;
    stow(&service, house).await;

    let asked = pinv.run(&["location", "delete", "1"]).await;
    let refused = pinv
        .run(&["location", "delete", "1", "--yes", "--json"])
        .await;
    let both = pinv
        .run(&[
            "location",
            "delete",
            "1",
            "--unlink",
            "--move-contents-to",
            "2",
            "--yes",
        ])
        .await;
    let unknown = pinv
        .run(&[
            "location",
            "delete",
            "1",
            "--move-contents-to",
            "9",
            "--dry-run",
        ])
        .await;
    let missing = pinv.run(&["location", "delete", "9", "--dry-run"]).await;

    assert_eq!((asked.code, both.code), (Some(2), Some(2)));
    assert_eq!((refused.code, unknown.code), (Some(1), Some(3)));
    assert_eq!(missing.code, Some(3));
    let error: Value = serde_json::from_str(&refused.stderr).unwrap();
    assert_eq!(error["code"], "not_empty");
    assert_eq!(json_of(&pinv, &["location", "list"]).await["total"], 1);
}

#[tokio::test]
async fn contents_move_or_are_unlinked_when_asked() {
    let (pinv, service, _dir) = inventory().await;
    let house = place(&service, "House", None).await;
    let box_ = place(&service, "Box", Some(house)).await;
    let shed = place(&service, "Shed", None).await;
    stow(&service, box_).await;

    let moved = json_of(
        &pinv,
        &[
            "location",
            "delete",
            "2",
            "--move-contents-to",
            "3",
            "--yes",
        ],
    )
    .await;
    let after_move = json_of(&pinv, &["item", "get", "1"]).await;
    let unlinked = pinv
        .run(&["location", "delete", "3", "--unlink", "--yes"])
        .await;
    let after_unlink = json_of(&pinv, &["item", "get", "1"]).await;

    assert_eq!(moved, json!({"deleted": box_}));
    assert_eq!(after_move["location_id"], shed);
    assert_eq!(unlinked.stdout, "deleted location #3\n");
    assert_eq!(after_unlink["location_id"], Value::Null);
}

/// The locations and items of a server, without the codes and times that tell two servers apart.
async fn stored(pinv: &Pinv) -> [Value; 2] {
    let mut lists = [
        json_of(pinv, &["location", "list"]).await,
        json_of(pinv, &["item", "list"]).await,
    ];
    for list in &mut lists {
        for record in list["items"].as_array_mut().unwrap() {
            record
                .as_object_mut()
                .unwrap()
                .retain(|key, _| !matches!(key.as_str(), "code" | "created_at" | "updated_at"));
        }
    }
    lists
}

/// Runs `command` for real on one server, and sends what it plans to the other.
async fn both_ways(planned: &Pinv, root: &str, real: &Pinv, command: &[&str]) {
    let plan = json_of(planned, &[command, &["--dry-run"]].concat()).await;
    send_plan(root, &plan).await;
    json_of(real, &[command, &["--yes"]].concat()).await;

    assert_eq!(stored(planned).await, stored(real).await, "{command:?}");
}

#[tokio::test]
async fn the_planned_requests_are_the_ones_sent() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Location, "room", FieldType::Text).await;
    let root = base.strip_suffix("/api/v1").unwrap();
    let planned = Pinv::new(root);
    let (real, real_service, _real_dir) = inventory().await;
    let writes: [&[&str]; 6] = [
        &["location", "add", "--name", "House"],
        &[
            "location",
            "add",
            "--name",
            "Box",
            "--parent-id",
            "1",
            "--description",
            "Red",
            "--set",
            "room=G1",
        ],
        &["location", "add", "--name", "Tray", "--parent-id", "2"],
        &[
            "location",
            "edit",
            "2",
            "--name",
            "Crate",
            "--description",
            "",
            "--unset",
            "room",
        ],
        &["location", "move", "2", "--top-level"],
        &["location", "move", "2", "--to", "1"],
    ];
    for command in writes {
        both_ways(&planned, root, &real, command).await;
    }
    for service in [&service, &real_service] {
        stow(service, 2).await;
    }

    for command in [
        &["location", "delete", "2", "--move-contents-to", "1"][..],
        // Refused by the server if the query were lost, as the item and Tray are in it.
        &["location", "delete", "1", "--unlink"],
        &["location", "delete", "3"],
    ] {
        both_ways(&planned, root, &real, command).await;
    }
}

/// A server that has a location under any ID, and notes each deletion it is sent.
async fn noting_deletions() -> (String, Arc<Mutex<Vec<String>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let noted = sent.clone();
    let location = json!({"id": 4, "name": "Box", "parent_id": null, "description": "",
        "extra": {}, "created_at": "", "updated_at": ""});
    let router = Router::new().fallback(async move |method: Method, uri: Uri| {
        if method == Method::DELETE {
            noted.lock().unwrap().push(uri.to_string());
            return StatusCode::NO_CONTENT.into_response();
        }
        Json(location).into_response()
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

    for options in [&[][..], &["--unlink"], &["--move-contents-to", "7"]] {
        let command = [&["location", "delete", "4"], options].concat();
        let plan = json_of(&pinv, &[&command[..], &["--dry-run"]].concat()).await;
        planned.push(plan["requests"][0]["path"].as_str().unwrap().to_owned());
        json_of(&pinv, &[&command[..], &["--yes"]].concat()).await;
    }

    assert_eq!(*sent.lock().unwrap(), planned);
}

#[tokio::test]
async fn a_parent_is_shown_by_its_path_with_hidden_characters_escaped() {
    let (pinv, service, _dir) = inventory().await;
    let house = place(&service, "House\u{1b}", None).await;
    let room = place(&service, "Room", Some(house)).await;
    place(&service, "Box", Some(room)).await;

    let shown = pinv.run(&["location", "get", "3"]).await.stdout;

    assert!(
        shown.starts_with("#3 Box\nparent: House\\u{1b} / Room (#2)\ncreated: "),
        "{shown}"
    );
}
