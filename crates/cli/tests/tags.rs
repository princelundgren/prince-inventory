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
    let text = pinv.run(&["--dry-run", "tag", "add", "spares"]).await;
    let invalid = pinv.run(&["tag", "add", " ", "--dry-run"]).await;
    let kept = pinv.run(&["tag", "list"]).await;

    let plan: serde_json::Value = serde_json::from_str(&add.stdout).unwrap();
    assert_eq!(
        plan,
        serde_json::json!({"dry_run": true, "requests": [
            {"method": "POST", "path": "/api/v1/tags", "body": {"name": "spares"}}
        ]})
    );
    assert_eq!(text.code, Some(0));
    assert_eq!(
        text.stdout,
        "dry run, nothing is sent:\nPOST /api/v1/tags\n  {\n    \"name\": \"spares\"\n  }\n"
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
