mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use cli::{Pinv, json_of};
use common::serve;
use prince_inventory_core::{CommentTarget, ItemDraft, ItemId, LocationDraft, LocationId};
use prince_inventory_server::service::Service;
use serde_json::json;
use tempfile::TempDir;

async fn inventory() -> (Pinv, Service, TempDir) {
    let (base, service, dir) = serve().await;
    service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    service
        .create_location(&LocationDraft::new("Shed"))
        .await
        .unwrap();
    let pinv = Pinv::new(base.strip_suffix("/api/v1").unwrap());
    (pinv, service, dir)
}

#[tokio::test]
async fn each_owner_lists_its_own_comments() {
    let (pinv, service, _dir) = inventory().await;
    service
        .create_comment(CommentTarget::Item(ItemId(1)), "First note")
        .await
        .unwrap();
    service
        .create_comment(CommentTarget::Item(ItemId(1)), "Second note")
        .await
        .unwrap();
    service
        .create_comment(CommentTarget::Location(LocationId(1)), "Top rack")
        .await
        .unwrap();

    let items = pinv
        .run(&["comment", "list", "--item", "1", "--limit", "1"])
        .await;
    let locations = json_of(&pinv, &["comment", "list", "--location", "1"]).await;

    assert_eq!(items.code, Some(0), "{}", items.stderr);
    assert!(items.stdout.contains("#1 ("), "{}", items.stdout);
    assert!(items.stdout.contains("  First note\n"), "{}", items.stdout);
    assert!(
        items
            .stdout
            .contains("1 more of 2: continue with --offset 1"),
        "{}",
        items.stdout
    );
    assert_eq!(
        (&locations["total"], &locations["items"][0]["body"]),
        (&json!(1), &json!("Top rack"))
    );

    for (options, exit) in [
        (&["--item", "9"][..], 3),
        (&[], 2),
        (&["--item", "1", "--location", "1"], 2),
        (&["--item", "1", "--dry-run"], 2),
    ] {
        let run = pinv.run(&[&["comment", "list"], options].concat()).await;
        assert_eq!(run.code, Some(exit), "{options:?}: {}", run.stderr);
    }
}

#[tokio::test]
async fn hidden_characters_in_comments_are_escaped() {
    let (pinv, service, _dir) = inventory().await;
    service
        .create_comment(CommentTarget::Item(ItemId(1)), "a\u{200b}b")
        .await
        .unwrap();
    let list = ["comment", "list", "--item", "1"];

    let text = pinv.run(&list).await;
    let json = pinv.run(&[&list[..], &["--json"]].concat()).await;

    for run in [text, json] {
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert!(!run.stdout.contains('\u{200b}'), "{:?}", run.stdout);
    }
}

#[tokio::test]
async fn comments_are_added_edited_and_deleted_with_dry_run_support() {
    let (pinv, _service, _dir) = inventory().await;

    let plan = json_of(
        &pinv,
        &[
            "comment",
            "add",
            "--item",
            "1",
            "--body",
            "Replaced chuck",
            "--dry-run",
        ],
    )
    .await;
    assert_eq!(plan["dry_run"], true);
    assert_eq!(plan["requests"][0]["method"], "POST");
    assert_eq!(plan["requests"][0]["path"], "/api/v1/items/1/comments");
    assert_eq!(
        plan["requests"][0]["body"],
        json!({"body": "Replaced chuck"})
    );

    let added = json_of(
        &pinv,
        &["comment", "add", "--item", "1", "--body", "Replaced chuck"],
    )
    .await;
    let id = added["id"].as_i64().unwrap().to_string();
    assert_eq!(added["entity_type"], "item");
    assert_eq!(added["body"], "Replaced chuck");

    let loc_added = pinv
        .run(&["comment", "add", "--location", "1", "--body", "Dry corner"])
        .await;
    assert_eq!(loc_added.code, Some(0), "{}", loc_added.stderr);
    assert!(
        loc_added.stdout.contains("location: #1"),
        "{}",
        loc_added.stdout
    );

    let edit_plan = json_of(
        &pinv,
        &["comment", "edit", &id, "--body", "New text", "--dry-run"],
    )
    .await;
    assert_eq!(edit_plan["requests"][0]["method"], "PATCH");
    assert_eq!(
        edit_plan["requests"][0]["path"],
        format!("/api/v1/comments/{id}")
    );

    let edited = json_of(&pinv, &["comment", "edit", &id, "--body", "New text"]).await;
    assert_eq!(edited["body"], "New text");

    let needs_yes = pinv.run(&["comment", "delete", &id]).await;
    assert_eq!(needs_yes.code, Some(2), "{}", needs_yes.stderr);

    let delete_plan = json_of(&pinv, &["comment", "delete", &id, "--dry-run"]).await;
    assert_eq!(delete_plan["requests"][0]["method"], "DELETE");
    assert_eq!(
        delete_plan["requests"][0]["path"],
        format!("/api/v1/comments/{id}")
    );

    let deleted = json_of(&pinv, &["comment", "delete", &id, "--yes"]).await;
    assert_eq!(deleted, json!({"deleted": added["id"]}));

    let missing = pinv
        .run(&["comment", "edit", &id, "--body", "Too late"])
        .await;
    assert_eq!(missing.code, Some(3), "{}", missing.stderr);

    let blank = pinv
        .run(&["comment", "add", "--item", "1", "--body", "   "])
        .await;
    assert_eq!(blank.code, Some(2), "{}", blank.stderr);
}
