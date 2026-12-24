mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::fs;
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::{Json, Router};
use cli::{Pinv, json_of};
use common::serve;
use prince_inventory_core::{AttachmentTarget, ItemDraft, ItemId, LocationDraft, LocationId};
use prince_inventory_server::service::Service;
use serde_json::{Value, json};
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

/// A folder with `files` in it.
fn folder(files: &[(&str, &[u8])]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, content) in files {
        fs::write(folder.path().join(name), content).unwrap();
    }
    folder
}

fn path(folder: &TempDir, name: &str) -> String {
    folder.path().join(name).to_str().unwrap().to_owned()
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

#[tokio::test]
async fn a_file_is_attached_and_listed() {
    let (pinv, _service, _dir) = inventory().await;
    let folder = folder(&[("manual.pdf", b"%PDF")]);
    let file = path(&folder, "manual.pdf");

    let added = json_of(&pinv, &["attach", "add", &file, "--item", "1"]).await;
    let shown = pinv.run(&["attach", "add", &file, "--location", "1"]).await;
    let list = pinv.run(&["attach", "list", "--item", "1"]).await;
    let listed = json_of(&pinv, &["attach", "list", "--item", "1"]).await;

    assert_eq!(
        (
            &added["entity_type"],
            &added["filename"],
            &added["size_bytes"]
        ),
        (&json!("item"), &json!("manual.pdf"), &json!(4))
    );
    assert!(
        shown
            .stdout
            .starts_with("#2 manual.pdf (application/pdf, 4 bytes)\nlocation: #1\nsha256: "),
        "{}",
        shown.stdout
    );
    assert_eq!(list.stdout, "#1 manual.pdf (application/pdf, 4 bytes)\n");
    assert_eq!(listed["items"], json!([added]));
}

#[tokio::test]
async fn the_type_is_guessed_or_given() {
    let (pinv, _service, _dir) = inventory().await;
    let folder = folder(&[("photo.PNG", b"x"), ("notes", b"x")]);
    let photo = path(&folder, "photo.PNG");
    let notes = path(&folder, "notes");

    for (file, options, name, media_type) in [
        (&photo, &[][..], "photo.PNG", "image/png"),
        (&notes, &[], "notes", "application/octet-stream"),
        (&notes, &["--filename", "a.txt"], "a.txt", "text/plain"),
        (
            &photo,
            &["--type", "text/csv; charset=utf-8"],
            "photo.PNG",
            "text/csv; charset=utf-8",
        ),
    ] {
        let command = [&["attach", "add", file, "--item", "1"], options].concat();
        let added = json_of(&pinv, &command).await;

        assert_eq!(
            (&added["filename"], &added["mime_type"]),
            (&json!(name), &json!(media_type)),
            "{options:?}"
        );
    }
}

#[tokio::test]
async fn a_file_that_cannot_be_attached_is_not() {
    let (pinv, _service, _dir) = inventory().await;
    let folder = folder(&[("a.txt", b"x")]);
    let file = path(&folder, "a.txt");
    let missing = path(&folder, "b.txt");

    for (options, exit) in [
        (&[&file, "--item", "9"][..], 3),
        (&[&file, "--item", "9", "--dry-run"], 3),
        (&[&file, "--location", "9", "--dry-run"], 3),
        (&[&missing, "--item", "1"], 1),
        (&["..", "--item", "1"], 2),
        (&[&file, "--item", "1", "--type", "text"], 2),
        (&[&file, "--item", "1", "--filename", "../a"], 2),
        (&[&file], 2),
        (&[&file, "--item", "1", "--location", "1"], 2),
    ] {
        let run = pinv.run(&[&["attach", "add"], options].concat()).await;

        assert_eq!(run.code, Some(exit), "{options:?}: {}", run.stderr);
    }
    for target in ["--item", "--location"] {
        let list = json_of(&pinv, &["attach", "list", target, "1"]).await;
        assert_eq!(list["total"], 0);
    }
}

#[tokio::test]
async fn a_dry_run_shows_the_file_and_sends_nothing() {
    let (pinv, _service, _dir) = inventory().await;
    let folder = folder(&[("a b.txt", b"four")]);
    let file = path(&folder, "a b.txt");

    let plan = json_of(
        &pinv,
        &["attach", "add", &file, "--location", "1", "--dry-run"],
    )
    .await;

    assert_eq!(
        plan["requests"],
        json!([{
            "method": "POST",
            "path": "/api/v1/locations/1/attachments?filename=a+b.txt",
            "body": {"filename": "a b.txt", "mime_type": "text/plain", "size_bytes": 4},
        }])
    );
    let list = json_of(&pinv, &["attach", "list", "--location", "1"]).await;
    assert_eq!(list["total"], 0);
}

/// A server that has a record under any ID, and notes the path of each upload it is sent.
async fn noting_uploads() -> (String, Arc<Mutex<Vec<String>>>) {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let noted = sent.clone();
    let router = Router::new().fallback(async move |method: Method, uri: Uri| {
        if method == Method::POST {
            noted.lock().unwrap().push(uri.to_string());
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        Json(
            json!({"id": 4, "name": "Drill", "description": "", "quantity": 1,
            "location_id": null, "extra": {}, "archived": false,
            "created_at": "", "updated_at": ""}),
        )
        .into_response()
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (url, sent)
}

#[tokio::test]
async fn the_planned_upload_path_is_the_one_sent() {
    let (url, sent) = noting_uploads().await;
    let pinv = Pinv::new(&url);
    let folder = folder(&[("a.txt", b"x")]);
    let file = path(&folder, "a.txt");
    let name = "å b&c=d+e%#?.txt";
    let command = ["attach", "add", &file, "--item", "4", "--filename", name];

    let plan = json_of(&pinv, &[&command[..], &["--dry-run"]].concat()).await;
    pinv.run(&command).await;

    let planned: Value = plan["requests"][0]["path"].clone();
    assert_eq!(json!(*sent.lock().unwrap()), json!([planned]));
}
