mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use cli::{Pinv, json_of};
use common::serve;
use prince_inventory_core::{AttachmentTarget, ItemDraft, ItemId, LocationDraft, LocationId};
use prince_inventory_server::service::Service;
use serde_json::json;
use tempfile::TempDir;

/// `pinv` against a fresh server with item 1 and location 1.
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

/// Stores a text file under `name` directly.
async fn attach(service: &Service, target: AttachmentTarget, name: &str) {
    service
        .attach(target, name, "text/plain", b"four".to_vec())
        .await
        .unwrap();
}

#[tokio::test]
async fn each_owner_lists_its_own_files() {
    let (pinv, service, _dir) = inventory().await;
    attach(&service, AttachmentTarget::Item(ItemId(1)), "a.txt").await;
    attach(&service, AttachmentTarget::Item(ItemId(1)), "b.txt").await;
    attach(&service, AttachmentTarget::Location(LocationId(1)), "c.txt").await;

    let items = pinv
        .run(&["attach", "list", "--item", "1", "--limit", "1"])
        .await;
    let locations = json_of(&pinv, &["attach", "list", "--location", "1"]).await;

    assert_eq!(
        items.stdout,
        "#1 a.txt (text/plain, 4 bytes)\n1 more of 2: continue with --offset 1\n"
    );
    assert_eq!(
        (&locations["total"], &locations["items"][0]["filename"]),
        (&json!(1), &json!("c.txt"))
    );
    for (options, exit) in [
        (&["--item", "9"][..], 3),
        (&[], 2),
        (&["--item", "1", "--location", "1"], 2),
        (&["--item", "1", "--dry-run"], 2),
    ] {
        let run = pinv.run(&[&["attach", "list"], options].concat()).await;

        assert_eq!(run.code, Some(exit), "{options:?}: {}", run.stderr);
    }
}

#[tokio::test]
async fn a_stored_name_is_not_printed_raw() {
    let (pinv, service, _dir) = inventory().await;
    attach(&service, AttachmentTarget::Item(ItemId(1)), "a\u{202e}b").await;
    let list = ["attach", "list", "--item", "1"];

    let text = pinv.run(&list).await;
    let json = pinv.run(&[&list[..], &["--json"]].concat()).await;

    for run in [text, json] {
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert!(!run.stdout.contains('\u{202e}'), "{:?}", run.stdout);
    }
}
