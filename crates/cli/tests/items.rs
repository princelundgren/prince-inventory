mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use axum::http::StatusCode;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use cli::Pinv;
use common::{define, http, serve};
use prince_inventory_core::{EntityType, FieldType, ItemDraft, MAX_EXTRA_BYTES};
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

/// The JSON a successful run of `args` prints.
async fn json_of(pinv: &Pinv, args: &[&str]) -> Value {
    let run = pinv.run(&[args, &["--json"]].concat()).await;
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{args:?}");
    serde_json::from_str(&run.stdout).unwrap()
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
            "#1 Hex key (quantity 1)\n#2 Hex bolt (quantity 1, archived)\n",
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
async fn a_failed_tag_reports_the_item_and_what_was_done() {
    let args = ["item", "add", "--name", "Drill", "--tag", "tools"];
    let created = json!({"method": "POST", "path": "/api/v1/items", "body": {"name": "Drill",
        "description": "", "quantity": 1, "location_id": null, "extra": {}, "archived": false}});
    let tagged = json!({"method": "PUT", "path": "/api/v1/items/7/tags/3"});

    for (tag_write, done) in [
        (StatusCode::INTERNAL_SERVER_ERROR, json!([created])),
        // The tag is added, and reading the tags back fails.
        (StatusCode::NO_CONTENT, json!([created, tagged])),
    ] {
        let pinv = Pinv::new(&failing_after_the_item(tag_write).await);

        let json = pinv.run(&[&args[..], &["--json"]].concat()).await;
        let text = pinv.run(&args).await;

        assert_eq!((json.code, json.stdout.as_str()), (Some(1), ""));
        let error: Value = serde_json::from_str(&json.stderr).unwrap();
        assert_eq!((&error["id"], &error["status"]), (&json!(7), &json!(500)));
        assert_eq!(error["done"], done);
        assert!(text.stderr.contains("item #7"), "{}", text.stderr);
        assert!(
            text.stderr.contains("\nPOST /api/v1/items\n"),
            "{}",
            text.stderr
        );
    }
}

#[tokio::test]
async fn a_failed_tag_reports_the_edit_that_was_done() {
    let pinv = Pinv::new(&failing_after_the_item(StatusCode::INTERNAL_SERVER_ERROR).await);
    let edit = ["item", "edit", "7", "--name", "Saw", "--add-tag", "tools"];

    let run = pinv.run(&[&edit[..], &["--json"]].concat()).await;

    let error: Value = serde_json::from_str(&run.stderr).unwrap();
    assert_eq!(error["id"], 7);
    assert_eq!(
        error["done"],
        json!([{"method": "PATCH", "path": "/api/v1/items/7", "body": {"name": "Saw"}}])
    );
}

/// Sends each planned request as it stands, `{id}` being the item the first of them creates.
async fn send_plan(root: &str, plan: &Value) {
    let mut id = String::new();
    for request in plan["requests"].as_array().unwrap() {
        let method = request["method"].as_str().unwrap().parse().unwrap();
        let path = request["path"].as_str().unwrap().replace("{id}", &id);
        let mut send = http().request(method, format!("{root}{path}"));
        if let Some(body) = request.get("body") {
            send = send.json(body);
        }
        let response = send.send().await.unwrap();
        assert!(response.status().is_success(), "{request}");
        if path == "/api/v1/items" {
            id = response.json::<Value>().await.unwrap()["id"].to_string();
        }
    }
}

/// The first item with its tags, without the times that tell two servers apart.
async fn stored(pinv: &Pinv) -> Value {
    let mut item = json_of(pinv, &["item", "get", "1"]).await;
    item.as_object_mut()
        .unwrap()
        .retain(|key, _| !matches!(key.as_str(), "created_at" | "updated_at"));
    item
}

#[tokio::test]
async fn the_planned_requests_are_the_ones_sent() {
    let (base, service, _dir) = serve().await;
    define(&service, EntityType::Item, "serial", FieldType::Text).await;
    service.create_tag("tools").await.unwrap();
    let root = base.strip_suffix("/api/v1").unwrap();
    let planned = Pinv::new(root);
    let (real, _service, _real_dir) = inventory().await;

    let edits: [&[&str]; 3] = [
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
    ];
    for command in edits {
        let plan = json_of(&planned, &[command, &["--dry-run"]].concat()).await;
        send_plan(root, &plan).await;
        json_of(&real, command).await;

        assert_eq!(stored(&planned).await, stored(&real).await, "{command:?}");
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
