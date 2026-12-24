mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use cli::Pinv;
use common::{define, serve};
use prince_inventory_core::{EntityType, FieldType, ItemDraft};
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
