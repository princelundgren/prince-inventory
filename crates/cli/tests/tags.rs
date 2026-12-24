mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use cli::Pinv;
use common::serve;
use prince_inventory_server::service::Service;
use tempfile::TempDir;

/// `pinv` against a server with these tags.
async fn with_tags(names: &[&str]) -> (Pinv, Service, TempDir) {
    let (base, service, dir) = serve().await;
    for name in names {
        service.create_tag(name).await.unwrap();
    }
    let pinv = Pinv::new(base.strip_suffix("/api/v1").unwrap());
    (pinv, service, dir)
}

#[tokio::test]
async fn a_page_says_when_there_is_more() {
    let (pinv, _service, _dir) = with_tags(&["b", "a", "c"]).await;

    let first = pinv.run(&["tag", "list", "--limit", "2"]).await;
    let rest = pinv.run(&["tag", "list", "--offset", "2"]).await;
    let beyond = pinv.run(&["tag", "list", "--offset", "3"]).await;
    let too_many = pinv.run(&["tag", "list", "--limit", "201"]).await;

    assert_eq!(
        first.stdout,
        "a\nb\n1 more of 3: continue with --offset 2\n"
    );
    assert_eq!(rest.stdout, "c\n");
    assert_eq!((beyond.code, beyond.stdout.as_str()), (Some(0), ""));
    assert_eq!(too_many.code, Some(2));
}

#[tokio::test]
async fn a_tag_is_found_beyond_the_first_page_and_in_any_letter_case() {
    let names: Vec<String> = (0..200).map(|number| format!("a{number:03}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).chain(["Öl"]).collect();
    let (pinv, _service, _dir) = with_tags(&names).await;

    let found = pinv.run(&["tag", "delete", " ÖL ", "--yes"]).await;
    let unknown = pinv.run(&["--json", "tag", "delete", "öl", "--yes"]).await;

    assert_eq!(
        (found.code, found.stdout.as_str()),
        (Some(0), "deleted tag Öl\n")
    );
    assert_eq!(unknown.code, Some(3));
    let error: serde_json::Value = serde_json::from_str(&unknown.stderr).unwrap();
    assert_eq!(error["code"], "unknown_tag");
    assert_eq!(error["detail"], "there is no tag 'öl'");
}

#[tokio::test]
async fn deleting_without_a_terminal_needs_yes() {
    let (pinv, _service, _dir) = with_tags(&["tools"]).await;

    let text = pinv.run(&["tag", "delete", "tools"]).await;
    let json = pinv.run(&["tag", "delete", "tools", "--json"]).await;
    let kept = pinv.run(&["tag", "list"]).await;
    let agreed = pinv
        .run(&["--yes", "--json", "tag", "delete", "tools"])
        .await;

    assert_eq!((text.code, json.code), (Some(2), Some(2)));
    let error: serde_json::Value = serde_json::from_str(&json.stderr).unwrap();
    assert_eq!(error["code"], "confirmation_required");
    assert_eq!(kept.stdout, "tools\n");
    assert_eq!(agreed.code, Some(0));
    let deleted: serde_json::Value = serde_json::from_str(&agreed.stdout).unwrap();
    assert_eq!(deleted, serde_json::json!({"deleted": "tools"}));
}

#[tokio::test]
async fn a_tag_with_an_escape_sequence_is_not_printed_raw() {
    let (pinv, _service, _dir) = with_tags(&["a\u{1b}b"]).await;

    let listed = pinv.run(&["tag", "list"]).await;
    let deleted = pinv.run(&["tag", "delete", "a\u{1b}b", "--yes"]).await;

    assert_eq!(listed.stdout, "a\\u{1b}b\n");
    assert_eq!(deleted.stdout, "deleted tag a\\u{1b}b\n");
}

#[tokio::test]
async fn an_added_tag_is_stored() {
    let (pinv, _service, _dir) = with_tags(&[]).await;

    let added = pinv.run(&["tag", "add", " Tools "]).await;
    let listed = pinv.run(&["tag", "list"]).await;

    assert_eq!(added.stdout, "added tag Tools\n", "{}", added.stderr);
    assert_eq!(listed.stdout, "Tools\n");
}

#[tokio::test]
async fn a_dry_run_changes_nothing() {
    let (pinv, _service, _dir) = with_tags(&["tools"]).await;

    let add = pinv
        .run(&["tag", "add", "spares", "--dry-run", "--json"])
        .await;
    let add_text = pinv.run(&["tag", "add", "spares", "--dry-run"]).await;
    let delete = pinv.run(&["--dry-run", "tag", "delete", "tools"]).await;
    let invalid = pinv.run(&["tag", "add", " ", "--dry-run"]).await;
    let kept = pinv.run(&["tag", "list"]).await;

    let plan: serde_json::Value = serde_json::from_str(&add.stdout).unwrap();
    assert_eq!(
        plan,
        serde_json::json!({"dry_run": true, "requests": [
            {"method": "POST", "path": "/api/v1/tags", "body": {"name": "spares"}}
        ]})
    );
    assert_eq!(
        add_text.stdout,
        "dry run, nothing is sent:\nPOST /api/v1/tags\n  {\n    \"name\": \"spares\"\n  }\n"
    );
    assert_eq!(delete.code, Some(0));
    assert_eq!(
        delete.stdout,
        "dry run, nothing is sent:\nDELETE /api/v1/tags/1\n"
    );
    assert_eq!(invalid.code, Some(2));
    assert_eq!(kept.stdout, "tools\n");
}

#[tokio::test]
async fn a_dry_run_of_a_read_is_refused() {
    let (pinv, _service, _dir) = with_tags(&[]).await;

    for command in [&["tag", "list"][..], &["status"]] {
        let run = pinv.run(&[command, &["--dry-run"]].concat()).await;

        assert_eq!((run.code, run.stdout.as_str()), (Some(2), ""));
        assert!(run.stderr.contains("--dry-run"), "{}", run.stderr);
    }
}
