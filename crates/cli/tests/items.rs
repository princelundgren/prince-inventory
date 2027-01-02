mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

#[cfg(target_os = "linux")]
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use cli::{Pinv, json_of, send_plan};
use common::{define, serve};
use prince_inventory_core::{
    AttachmentTarget, EntityType, FieldType, ItemDraft, ItemId, ItemPatch, LocationDraft,
    MAX_EXTRA_BYTES, PageRequest,
};
use prince_inventory_server::service::Service;
use serde_json::{Value, json};
use tempfile::TempDir;

/// `pinv` against a fresh server with a text field `serial` and a tag `tools`.
async fn inventory() -> (Pinv, Service, TempDir) {
    let (base, service, dir) = serve().await;
    define(&service, EntityType::Item, "serial", FieldType::Text).await;
    service.create_tag("tools").await.unwrap();
    let pinv = Pinv::new(base.strip_suffix("/api/v1").unwrap());
    (pinv, service, dir)
}

#[tokio::test]
async fn pictures_are_found_by_every_word_and_put_on_and_off_an_item() {
    let (pinv, service, _dir) = inventory().await;
    let picture = async || {
        let item = service.get_item(ItemId(1)).await.unwrap();
        item.picture.map(String::from)
    };

    let found = pinv.run(&["pictures", "DRILL", "battery"]).await;
    pinv.run(&[
        "item",
        "add",
        "--name",
        "Drill",
        "--picture",
        "cordless-drill",
    ])
    .await;

    assert_eq!(
        found.stdout,
        "cordless-drill  Cordless drill (Power tools)\n"
    );
    assert_eq!(picture().await.as_deref(), Some("cordless-drill"));
    let shown = pinv.run(&["item", "get", "1"]).await;
    assert!(shown.stdout.contains("\npicture: cordless-drill"));
    pinv.run(&["item", "edit", "1", "--picture", "hammer"])
        .await;
    assert_eq!(picture().await.as_deref(), Some("hammer"));
    pinv.run(&["item", "edit", "1", "--no-picture"]).await;
    assert_eq!(picture().await, None);
}

#[tokio::test]
async fn an_items_images_are_listed_in_their_order() {
    let (pinv, service, _dir) = inventory().await;
    let saw = service
        .create_item(&ItemDraft::new("saw"))
        .await
        .unwrap()
        .id;
    let attach = async |name: &str| {
        let target = AttachmentTarget::Item(saw);
        let photo = service.attach(target, name, "image/png", name.into());
        photo.await.unwrap().id
    };
    let first = attach("a.png").await;
    let second = attach("b.png").await;
    let patch = ItemPatch {
        picture_attachment_ids: Some(vec![second, first]),
        ..ItemPatch::default()
    };
    service.patch_item(saw, &patch).await.unwrap();

    let got = pinv.run(&["item", "get", "1"]).await;

    assert!(got.stdout.contains("\nimages: 2, 1"), "{}", got.stdout);
}

#[tokio::test]
async fn a_picture_the_library_does_not_have_is_refused_before_anything_is_written() {
    let (pinv, service, _dir) = inventory().await;
    let item = service.create_item(&ItemDraft::new("saw")).await.unwrap();

    for (args, exit, code) in [
        (&["item", "add", "--name", "awl"][..], 3, "unknown_picture"),
        (
            &["item", "edit", "1", "--name", "awl"],
            3,
            "unknown_picture",
        ),
    ] {
        let refused = pinv
            .run(&[args, &["--picture", "sonic-screwdriver", "--json"]].concat())
            .await;

        assert_eq!(refused.code, Some(exit), "{args:?}");
        assert!(refused.stderr.contains(code), "{}", refused.stderr);
    }
    let malformed = pinv
        .run(&["item", "edit", "1", "--picture", "Bow saw"])
        .await;
    assert_eq!(malformed.code, Some(2), "{}", malformed.stderr);
    assert_eq!(service.get_item(item.id).await.unwrap().name, "saw");
    let filter = Default::default();
    let items = service.list_items(&filter, PageRequest::default()).await;
    assert_eq!(items.unwrap().total, 1);
}

#[tokio::test]
async fn archived_items_are_listed_and_searched_only_when_asked() {
    let (pinv, service, _dir) = inventory().await;
    service
        .create_item(&ItemDraft::new("Hex key"))
        .await
        .unwrap();
    let mut old = ItemDraft::new("Hex bolt");
    old.archived = true;
    service.create_item(&old).await.unwrap();

    for (archived, lines) in [
        (&[][..], "#1 Hex key (quantity 1)\n"),
        (
            &["--archived", "only"],
            "#2 Hex bolt (quantity 1, archived)\n",
        ),
        (
            &["--archived", "include"],
            "#2 Hex bolt (quantity 1, archived)\n#1 Hex key (quantity 1)\n",
        ),
    ] {
        let list = pinv.run(&[&["item", "list"], archived].concat()).await;
        let found = pinv
            .run(&[&["item", "search", "hex"], archived].concat())
            .await;

        assert_eq!(list.stdout, lines);
        assert_eq!(found.stdout.lines().count(), lines.lines().count());
    }
    let page = json_of(&pinv, &["item", "list", "--limit", "1"]).await;
    assert_eq!((&page["total"], &page["limit"]), (&json!(1), &json!(1)));
}

#[tokio::test]
async fn items_are_narrowed_by_location_tag_and_field() {
    let (pinv, service, _dir) = inventory().await;
    let room = service.create_location(&LocationDraft::new("Room")).await;
    let mut drawer = LocationDraft::new("Drawer");
    drawer.parent_id = Some(room.unwrap().id);
    let drawer = service.create_location(&drawer).await.unwrap().id;
    let mut key = ItemDraft::new("Hex key");
    key.location_id = Some(drawer);
    key.extra.insert("serial".to_owned(), json!("A=1"));
    define(&service, EntityType::Item, "size", FieldType::Integer).await;
    key.extra.insert("size".to_owned(), json!(5));
    let key = service.create_item(&key).await.unwrap().id;
    let tools = service.list_tags(PageRequest::default()).await.unwrap();
    service.add_item_tag(key, tools.items[0].id).await.unwrap();
    let spares = service.create_tag("spares").await.unwrap().id;
    define(&service, EntityType::Item, "part", FieldType::Text).await;
    let mut bolt = ItemDraft::new("Hex bolt");
    bolt.extra.insert("part".to_owned(), json!("P1"));
    let bolt = service.create_item(&bolt).await.unwrap().id;
    service.add_item_tag(bolt, spares).await.unwrap();

    for (filter, matches) in [
        (&["--location", "1"][..], false),
        (&["--location", "1", "--nested"], true),
        (&["--location", "2", "--tag", "TOOLS"], true),
        (&["--tag", "tools"], true),
        (&["--tag", "tools", "--tag", "spares"], false),
        (&["--tag", "spares", "--tag", "tools"], false),
        (&["--field", "serial=A=1"], true),
        (&["--field", "serial=A"], false),
        (&["--field", "serial=A=1", "--field", "part=P1"], false),
        (&["--field", "part=P1", "--field", "serial=A=1"], false),
        (&["--tag", "tools", "--field", "serial=A"], false),
        (&["--field-min", "size=5", "--field-max", "size=5"], true),
        (&["--field-min", "size=6"], false),
        (&["--field-max", "size=4"], false),
        (
            &[
                "--name",
                "KEY",
                "--quantity-min",
                "1",
                "--quantity-max",
                "1",
            ],
            true,
        ),
        (&["--quantity-min", "2"], false),
        (&["--quantity-max", "0"], false),
        (
            &[
                "--name",
                "key",
                "--created-from",
                "2000-01-01T00:00:00Z",
                "--updated-from",
                "2000-01-01T00:00:00Z",
            ],
            true,
        ),
        (&["--created-from", "2100-01-01T00:00:00Z"], false),
        (&["--updated-from", "2100-01-01T00:00:00Z"], false),
        (&["--created-before", "2000-01-01T00:00:00Z"], false),
        (&["--updated-before", "2000-01-01T00:00:00Z"], false),
    ] {
        for command in [&["item", "list"][..], &["item", "search", "hex"]] {
            let run = pinv.run(&[command, filter].concat()).await;

            let expected = if matches {
                "#1 Hex key (quantity 1) in Room / Drawer (#2)\n"
            } else {
                ""
            };
            assert_eq!(
                (run.code, run.stdout.as_str()),
                (Some(0), expected),
                "{command:?} {filter:?}: {}",
                run.stderr
            );
        }
    }
    for (filter, exit) in [
        (&["--nested"][..], 2),
        (&["--field", "serial"], 2),
        (&["--field", "colour=red"], 2),
        (&["--field-min", "size"], 2),
        (&["--field-max", "serial=1"], 2),
        (&["--quantity-min=-1"], 2),
        (&["--created-from", "now"], 2),
        (&["--tag", "unknown"], 3),
        (&["--location", "9"], 3),
    ] {
        let run = pinv.run(&[&["item", "list"], filter].concat()).await;

        assert_eq!(run.code, Some(exit), "{filter:?}: {}", run.stderr);
    }
}

#[tokio::test]
async fn stored_escape_sequences_are_not_printed_raw() {
    const RAW: [char; 4] = ['\u{1b}', '\u{9b}', '\u{202e}', '\r'];
    let (pinv, service, _dir) = inventory().await;
    let stored = "a\u{1b}[2J\u{9b}\u{202e}\rb";
    let mut draft = ItemDraft::new(stored);
    draft.description = format!("{stored}\nsecond line");
    draft.extra.insert("serial".to_owned(), json!(stored));
    let item = service.create_item(&draft).await.unwrap();
    let tag = service.create_tag(stored).await.unwrap();
    service.add_item_tag(item.id, tag.id).await.unwrap();
    let place = service.create_location(&LocationDraft::new(stored)).await;
    pinv.run(&[
        "item",
        "move",
        "1",
        "--to",
        &place.unwrap().id.0.to_string(),
    ])
    .await;

    for command in [
        &["item", "get", "1"][..],
        &["item", "list"],
        &["item", "search", "a"],
        &["tag", "list"],
    ] {
        for json in [&[][..], &["--json"]] {
            let run = pinv.run(&[command, json].concat()).await;

            assert_eq!(run.code, Some(0), "{command:?}");
            assert!(!run.stdout.contains(RAW), "{command:?}: {:?}", run.stdout);
        }
    }
    let shown = pinv.run(&["item", "get", "1"]).await.stdout;
    assert!(
        shown.contains("\nfields:\n  serial: a\\u{1b}[2J"),
        "{shown}"
    );
    assert!(shown.contains("\ntags: a\\u{1b}"), "{shown}");
    assert!(shown.contains("\nlocation: a\\u{1b}[2J"), "{shown}");
    assert!(shown.ends_with("\n  second line\n"), "{shown}");
    let got = json_of(&pinv, &["item", "get", "1"]).await;
    assert_eq!(got["name"], stored);
    assert_eq!(got["tags"], json!([{"id": tag.id.0, "name": stored}]));
}

const ADD: &[&str] = &[
    "item",
    "add",
    "--name",
    "Drill",
    "--description",
    "Cordless",
    "--quantity",
    "2",
    "--set",
    "serial=A=1",
    "--tag",
    "TOOLS",
];

#[tokio::test]
async fn an_item_is_added_with_fields_and_tags() {
    let (pinv, _service, _dir) = inventory().await;

    let plan = json_of(&pinv, &[ADD, &["--tag", "tools", "--dry-run"]].concat()).await;
    assert_eq!(
        plan["requests"],
        json!([{
            "method": "POST",
            "path": "/api/v1/items",
            "body": {
                "name": "Drill",
                "description": "Cordless",
                "quantity": 2,
                "location_id": null,
                "extra": {"serial": "A=1"},
                "archived": false,
                "tag_ids": [1]
            }
        }])
    );

    let added = json_of(&pinv, ADD).await;

    assert_eq!(added["name"], "Drill");
    assert_eq!(added["description"], "Cordless");
    assert_eq!(added["quantity"], 2);
    assert_eq!(added["extra"], json!({"serial": "A=1"}));
    assert_eq!(added["tags"], json!([{"id": 1, "name": "tools"}]));
    assert_eq!(json_of(&pinv, &["item", "get", "1"]).await, added);
}

#[tokio::test]
async fn an_item_that_cannot_be_added_whole_is_not_added() {
    let (pinv, _service, _dir) = inventory().await;

    for (options, exit) in [
        (&["--tag", "tools", "--tag", "spares"][..], 3),
        (&["--set", "colour=red"], 2),
        (&["--quantity=-1"], 2),
        (&["--location-id", "9", "--dry-run"], 3),
    ] {
        let run = pinv
            .run(&[&["item", "add", "--name", "Drill"], options].concat())
            .await;

        assert_eq!(run.code, Some(exit), "{options:?}: {}", run.stderr);
    }
    assert_eq!(json_of(&pinv, &["item", "list"]).await["total"], 0);
}

/// A server that creates or changes item 7, answers the tag write with `tag_write`, and then fails.
async fn failing_after_the_item(tag_write: StatusCode) -> String {
    let tags =
        json!({"items": [{"id": 3, "name": "tools"}], "total": 1, "limit": 200, "offset": 0});
    let item = json!({"id": 7, "name": "Drill", "description": "", "quantity": 1,
        "location_id": null, "extra": {}, "archived": false, "created_at": "", "updated_at": ""});
    let changed = item.clone();
    let router = Router::new()
        .route("/api/v1/tags", get(async move || Json(tags)))
        .route("/api/v1/items/7", patch(async move || Json(changed)))
        .route(
            "/api/v1/items",
            post(async move || (StatusCode::CREATED, Json(item))),
        )
        .route("/api/v1/items/7/tags/3", put(async move || tag_write))
        .fallback(async || StatusCode::INTERNAL_SERVER_ERROR);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

#[tokio::test]
async fn a_failed_read_back_after_add_reports_the_item_and_what_was_done() {
    let args = ["item", "add", "--name", "Drill", "--tag", "tools"];
    let created = json!({"method": "POST", "path": "/api/v1/items", "body": {"name": "Drill",
        "description": "", "quantity": 1, "location_id": null, "extra": {}, "archived": false,
        "tag_ids": [3]}});

    // Creating the item with tags succeeds, and reading the tags back fails.
    let pinv = Pinv::new(&failing_after_the_item(StatusCode::INTERNAL_SERVER_ERROR).await);

    let json = pinv.run(&[&args[..], &["--json"]].concat()).await;
    let text = pinv.run(&args).await;

    assert_eq!((json.code, json.stdout.as_str()), (Some(1), ""));
    let error: Value = serde_json::from_str(&json.stderr).unwrap();
    assert_eq!((&error["id"], &error["status"]), (&json!(7), &json!(500)));
    assert_eq!(error["done"], json!([created]));
    assert!(text.stderr.contains("item #7"), "{}", text.stderr);
    assert!(
        text.stderr.contains("\nPOST /api/v1/items\n"),
        "{}",
        text.stderr
    );
}

#[tokio::test]
async fn a_failed_tag_reports_the_edit_that_was_done() {
    let edit = ["item", "edit", "7", "--name", "Saw", "--add-tag", "tools"];
    let patched = json!({"method": "PATCH", "path": "/api/v1/items/7", "body": {"name": "Saw"}});
    let tagged = json!({"method": "PUT", "path": "/api/v1/items/7/tags/3"});

    for (tag_write, done) in [
        (StatusCode::INTERNAL_SERVER_ERROR, json!([patched])),
        // The tag is added, and reading the tags back fails.
        (StatusCode::NO_CONTENT, json!([patched, tagged])),
    ] {
        let pinv = Pinv::new(&failing_after_the_item(tag_write).await);

        let run = pinv.run(&[&edit[..], &["--json"]].concat()).await;

        assert_eq!((run.code, run.stdout.as_str()), (Some(1), ""));
        let error: Value = serde_json::from_str(&run.stderr).unwrap();
        assert_eq!((&error["id"], &error["status"]), (&json!(7), &json!(500)));
        assert_eq!(error["done"], done);
    }
}

/// The first item with its tags, without the codes and times that tell two servers apart.
async fn stored(pinv: &Pinv) -> Value {
    let mut item = json_of(pinv, &["item", "get", "1"]).await;
    item.as_object_mut()
        .unwrap()
        .retain(|key, _| !matches!(key.as_str(), "code" | "created_at" | "updated_at"));
    item
}

#[tokio::test]
async fn the_planned_requests_are_the_ones_sent() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Item, "serial", FieldType::Text).await;
    service.create_tag("tools").await.unwrap();
    let root = base.strip_suffix("/api/v1").unwrap();
    let planned = Pinv::new(root);
    let (real, real_service, _real_dir) = inventory().await;
    for service in [&service, &real_service] {
        let shelf = LocationDraft::new("Shelf");
        service.create_location(&shelf).await.unwrap();
    }

    let writes: [&[&str]; 5] = [
        ADD,
        &[
            "item",
            "edit",
            "1",
            "--name",
            "Driver",
            "--quantity",
            "3",
            "--unset",
            "serial",
            "--remove-tag",
            "tools",
            "--archive",
        ],
        &[
            "item",
            "edit",
            "1",
            "--description",
            "",
            "--set",
            "serial=x",
            "--add-tag",
            "tools",
            "--unarchive",
        ],
        &["item", "move", "1", "--to", "1"],
        &["item", "adjust", "1", "-2"],
    ];
    for command in writes {
        let plan = json_of(&planned, &[command, &["--dry-run"]].concat()).await;
        send_plan(root, &plan).await;
        json_of(&real, command).await;

        assert_eq!(stored(&planned).await, stored(&real).await, "{command:?}");
    }
    let delete = ["item", "delete", "1"];
    let plan = json_of(&planned, &[&delete[..], &["--dry-run"]].concat()).await;
    send_plan(root, &plan).await;
    let deleted = json_of(&real, &[&delete[..], &["--yes"]].concat()).await;

    assert_eq!(deleted, json!({"deleted": 1}));
    for pinv in [&planned, &real] {
        assert_eq!(json_of(pinv, &["item", "list"]).await["total"], 0);
    }
}

#[tokio::test]
async fn editing_only_tags_leaves_updated_at_alone() {
    let (pinv, _service, _dir) = inventory().await;
    let added = json_of(&pinv, &["item", "add", "--name", "Drill"]).await;
    let edit = ["item", "edit", "1", "--add-tag", "tools"];

    let plan = json_of(&pinv, &[&edit[..], &["--dry-run"]].concat()).await;
    let tagged = json_of(&pinv, &edit).await;

    assert_eq!(
        plan["requests"],
        json!([{"method": "PUT", "path": "/api/v1/items/1/tags/1"}])
    );
    assert_eq!(tagged["updated_at"], added["updated_at"]);
    assert_eq!(tagged["tags"], json!([{"id": 1, "name": "tools"}]));
}

#[tokio::test]
async fn an_item_is_archived_and_found_again() {
    let (pinv, _service, _dir) = inventory().await;
    json_of(&pinv, &["item", "add", "--name", "Drill"]).await;

    let archived = json_of(&pinv, &["item", "edit", "1", "--archive"]).await;
    let listed = json_of(&pinv, &["item", "list"]).await;
    let back = json_of(&pinv, &["item", "edit", "1", "--unarchive"]).await;

    assert_eq!(
        (&archived["archived"], &listed["total"]),
        (&json!(true), &json!(0))
    );
    assert_eq!(back["archived"], false);
}

#[tokio::test]
async fn an_empty_description_clears_it() {
    let (pinv, _service, _dir) = inventory().await;
    json_of(&pinv, ADD).await;

    let cleared = json_of(&pinv, &["item", "edit", "1", "--description", ""]).await;

    assert_eq!(
        (&cleared["name"], &cleared["description"]),
        (&json!("Drill"), &json!(""))
    );
}

#[tokio::test]
async fn an_edit_that_cannot_be_made_is_refused() {
    let (pinv, _service, _dir) = inventory().await;
    let added = json_of(&pinv, &["item", "add", "--name", "Drill"]).await;

    for (options, exit) in [
        (&["1"][..], 2),
        (&["1", "--archive", "--unarchive"], 2),
        (&["1", "--name", " "], 2),
        (&["2", "--name", "Saw", "--dry-run"], 3),
        (&["2", "--add-tag", "tools"], 3),
        (&["1", "--name", "Saw", "--remove-tag", "spares"], 3),
        (&["1", "--add-tag", "tools", "--remove-tag", "TOOLS"], 2),
    ] {
        let run = pinv.run(&[&["item", "edit"], options].concat()).await;

        assert_eq!(run.code, Some(exit), "{options:?}: {}", run.stderr);
    }
    assert_eq!(json_of(&pinv, &["item", "get", "1"]).await, added);
}

#[tokio::test]
async fn fields_that_are_too_large_together_are_refused() {
    let (pinv, service, _dir) = inventory().await;
    json_of(&pinv, &["item", "add", "--name", "Drill"]).await;
    let value = "x".repeat(4000);
    let mut set = Vec::new();
    for number in 0..=MAX_EXTRA_BYTES / value.len() {
        let key = format!("text{number}");
        define(&service, EntityType::Item, &key, FieldType::Text).await;
        set.extend(["--set".to_owned(), format!("{key}={value}")]);
    }
    let set: Vec<&str> = set.iter().map(String::as_str).collect();

    for command in [
        &["item", "add", "--name", "Saw"][..],
        &["item", "edit", "1"],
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
async fn a_negative_adjustment_is_read_as_a_number() {
    let (pinv, _service, _dir) = inventory().await;
    json_of(
        &pinv,
        &["item", "add", "--name", "Screw", "--quantity", "5"],
    )
    .await;

    let adjusted = json_of(&pinv, &["item", "adjust", "1", "-2"]).await;

    assert_eq!(adjusted["quantity"], 3);
    for out_of_range in ["-4", "9223372036854775807"] {
        let run = pinv
            .run(&["item", "adjust", "1", out_of_range, "--dry-run"])
            .await;
        assert_eq!(run.code, Some(2), "{out_of_range}: {}", run.stderr);
    }
}

/// Linux only, as `/dev/full`, which refuses what is written to it, is.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_write_is_reported_when_its_answer_cannot_be_printed() {
    let (pinv, _service, _dir) = inventory().await;
    json_of(&pinv, &["item", "add", "--name", "Drill"]).await;

    for (command, method) in [
        (&["item", "adjust", "1", "2"][..], "POST"),
        (&["item", "move", "1", "--nowhere"], "PATCH"),
        (&["item", "delete", "1", "--yes"], "DELETE"),
    ] {
        let full = std::fs::File::options()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let mut run = pinv.command(&[command, &["--json"]].concat());
        // `output` would replace the standard output set here with a pipe.
        let child = run.stdout(full).stderr(Stdio::piped()).spawn().unwrap();
        let output = child.wait_with_output().await.unwrap();

        assert_eq!(output.status.code(), Some(1), "{command:?}");
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!((&error["code"], &error["id"]), (&json!("io"), &json!(1)));
        assert_eq!(error["done"][0]["method"], method);
    }
}

#[tokio::test]
async fn moving_an_item_out_clears_its_location() {
    let (pinv, service, _dir) = inventory().await;
    let shelf = LocationDraft::new("Shelf");
    service.create_location(&shelf).await.unwrap();
    json_of(
        &pinv,
        &["item", "add", "--name", "Drill", "--location-id", "1"],
    )
    .await;

    let neither = pinv.run(&["item", "move", "1"]).await;
    let nowhere_to_go = pinv
        .run(&["item", "move", "1", "--to", "9", "--dry-run"])
        .await;
    let there = pinv.run(&["item", "move", "1", "--to", "1"]).await;
    let moved = json_of(&pinv, &["item", "move", "1", "--nowhere"]).await;

    assert_eq!((neither.code, nowhere_to_go.code), (Some(2), Some(3)));
    assert_eq!(
        there.stdout,
        "#1 Drill (quantity 1)\nlocation: Shelf (#1)\n"
    );
    assert_eq!(moved["location_id"], Value::Null);
}

#[tokio::test]
async fn an_item_is_only_deleted_when_agreed_to() {
    let (pinv, _service, _dir) = inventory().await;
    json_of(&pinv, &["item", "add", "--name", "Drill"]).await;

    let refused = pinv.run(&["item", "delete", "1"]).await;
    let planned = pinv.run(&["item", "delete", "1", "--dry-run"]).await;
    let unknown = pinv.run(&["item", "delete", "2", "--dry-run"]).await;

    assert_eq!(refused.code, Some(2));
    assert_eq!(
        planned.stdout,
        "dry run, nothing is sent:\nDELETE /api/v1/items/1\n"
    );
    assert_eq!(unknown.code, Some(3));
    assert_eq!(json_of(&pinv, &["item", "list"]).await["total"], 1);
}

#[tokio::test]
async fn text_says_where_an_item_is_by_the_names_of_the_locations() {
    let (pinv, service, dir) = inventory().await;
    let shed = service.create_location(&LocationDraft::new("Shed")).await;
    let mut shelf = LocationDraft::new("Shelf");
    shelf.parent_id = Some(shed.unwrap().id);
    service.create_location(&shelf).await.unwrap();
    let manual = dir.path().join("manual.pdf");
    std::fs::write(&manual, "pdf").unwrap();
    let place = "Shed / Shelf (#2)";

    let added = pinv
        .run(&["item", "add", "--name", "Drill", "--location-id", "2"])
        .await;
    let attach = ["attach", "add", manual.to_str().unwrap(), "--item", "1"];
    json_of(&pinv, &attach).await;

    for command in [
        &["item", "get", "1"][..],
        &["item", "edit", "1", "--name", "Driver"],
        &["item", "move", "1", "--to", "2"],
        &["item", "adjust", "1", "1"],
    ] {
        let run = pinv.run(command).await;

        let line = format!("\nlocation: {place}\n");
        assert!(run.stdout.contains(&line), "{command:?}: {}", run.stdout);
    }
    assert!(
        added.stdout.contains(&format!("\nlocation: {place}\n")),
        "{}",
        added.stdout
    );
    for command in [&["item", "list"][..], &["item", "search", "driver"]] {
        let run = pinv.run(command).await;

        assert_eq!(
            run.stdout,
            format!("#1 Driver (quantity 2) in {place}\n"),
            "{command:?}"
        );
    }
    let shown = pinv.run(&["item", "get", "1"]).await.stdout;
    assert!(shown.contains("\nfiles: manual.pdf"), "{shown}");
    let got = json_of(&pinv, &["item", "get", "1"]).await;
    assert_eq!(got["location_id"], 2);
    assert!(got.get("files").is_none(), "{got}");
}

/// A server whose one item is in location 4, whose tree it answers with `tree`, and that notes
/// each request for it.
async fn with_tree(tree: (StatusCode, Value)) -> (String, Arc<Mutex<usize>>) {
    let reads = Arc::new(Mutex::new(0));
    let noted = reads.clone();
    let item = json!({"id": 7, "name": "Drill", "description": "", "quantity": 1,
        "location_id": 4, "extra": {}, "archived": false, "created_at": "", "updated_at": ""});
    let page = json!({"items": [item], "total": 1, "limit": 50, "offset": 0});
    let router = Router::new()
        .route(
            "/api/v1/locations/tree",
            get(move || async move {
                *noted.lock().unwrap() += 1;
                (tree.0, Json(tree.1))
            }),
        )
        .route("/api/v1/items", get(Json(page)))
        .route("/api/v1/items/7", patch(Json(item.clone())))
        .route("/api/v1/items/7/adjust", post(Json(item)));
    (serve_router(router).await, reads)
}

#[tokio::test]
async fn files_after_the_first_page_are_counted() {
    let item = json!({"id": 7, "name": "Drill", "description": "", "quantity": 1,
        "location_id": null, "extra": {}, "archived": false, "created_at": "", "updated_at": ""});
    let file = json!({"id": 1, "entity_type": "item", "entity_id": 7, "filename": "manual.pdf",
        "mime_type": "application/pdf", "sha256": "0".repeat(64), "size_bytes": 1,
        "created_at": ""});
    let files = json!({"items": [file], "total": 4, "limit": 1, "offset": 0});
    let router = Router::new()
        .route("/api/v1/items/7", get(Json(item)))
        .route("/api/v1/items/7/tags", get(Json(json!([]))))
        .route("/api/v1/items/7/attachments", get(Json(files)));
    let pinv = Pinv::new(&serve_router(router).await);

    let shown = pinv.run(&["item", "get", "7"]).await;

    assert_eq!(shown.stderr, "");
    assert!(
        shown.stdout.contains("manual.pdf, and 3 more"),
        "{}",
        shown.stdout
    );
}

async fn serve_router(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

#[tokio::test]
async fn a_location_without_a_name_to_show_is_shown_by_its_number() {
    for tree in [
        (StatusCode::INTERNAL_SERVER_ERROR, json!({})),
        (StatusCode::OK, json!([])),
    ] {
        let (url, reads) = with_tree(tree).await;
        let pinv = Pinv::new(&url);

        for command in [
            &["item", "move", "7", "--to", "4"][..],
            &["item", "adjust", "7", "1"],
        ] {
            let run = pinv.run(command).await;

            assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""));
            assert_eq!(run.stdout, "#7 Drill (quantity 1)\nlocation: #4\n");
        }
        let listed = pinv.run(&["item", "list"]).await;
        assert_eq!(listed.stdout, "#7 Drill (quantity 1) in #4\n");
        assert_eq!(*reads.lock().unwrap(), 3);
        json_of(&pinv, &["item", "list"]).await;
        assert_eq!(*reads.lock().unwrap(), 3, "--json reads no tree");
    }
}
