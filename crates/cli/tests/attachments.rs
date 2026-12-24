mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::fs;
use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::get;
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

/// Every byte value, several times over.
fn binary() -> Vec<u8> {
    (0..=255).cycle().take(10_000).collect()
}

#[tokio::test]
async fn a_file_comes_back_byte_for_byte() {
    let (pinv, service, _dir) = inventory().await;
    let item = AttachmentTarget::Item(ItemId(1));
    service
        .attach(item, "a\u{202e}b", "image/png", binary())
        .await
        .unwrap();
    let folder = folder(&[]);
    let (first, second) = (path(&folder, "first"), path(&folder, "second"));

    let get = ["attach", "get", "1", "--output"];
    let saved = pinv.run(&[&get[..], &[&first]].concat()).await;
    let record = json_of(&pinv, &[&get[..], &[&second]].concat()).await;
    let piped = pinv.command(&[&get[..], &["-"]].concat()).output().await;

    let piped = piped.unwrap();
    assert_eq!(piped.status.code(), Some(0));
    for content in [
        piped.stdout,
        fs::read(&first).unwrap(),
        fs::read(&second).unwrap(),
    ] {
        assert_eq!(content, binary());
    }
    assert_eq!(
        saved.stdout,
        format!("saved #1 a\\u{{202e}}b (image/png, 10000 bytes) to {first}\n")
    );
    assert_eq!(
        (&record["id"], &record["size_bytes"]),
        (&json!(1), &json!(10000))
    );
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
}

#[tokio::test]
async fn an_existing_file_is_kept() {
    let (pinv, _service, _dir) = inventory().await;
    let folder = folder(&[("kept", b"mine")]);
    let kept = path(&folder, "kept");

    // There is no attachment 9, so a request would have answered with exit code 3.
    let run = pinv
        .run(&["attach", "get", "9", "--output", &kept, "--json"])
        .await;

    assert_eq!(run.code, Some(1), "{}", run.stderr);
    let error: Value = serde_json::from_str(&run.stderr).unwrap();
    assert_eq!(error["code"], "io");
    assert_eq!(fs::read(&kept).unwrap(), b"mine");
}

#[cfg(unix)]
#[tokio::test]
async fn a_dangling_link_is_not_written_through() {
    let (pinv, service, _dir) = inventory().await;
    attach(&service, AttachmentTarget::Item(ItemId(1)), "a.txt").await;
    let folder = folder(&[]);
    let (link, target) = (path(&folder, "link"), path(&folder, "target"));
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let run = pinv.run(&["attach", "get", "1", "--output", &link]).await;

    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(!fs::exists(&target).unwrap());
}

#[tokio::test]
async fn nothing_is_saved_of_an_unknown_attachment() {
    let (pinv, _service, _dir) = inventory().await;
    let folder = folder(&[]);
    let file = path(&folder, "a");

    let run = pinv.run(&["attach", "get", "9", "--output", &file]).await;

    assert_eq!(run.code, Some(3), "{}", run.stderr);
    assert!(!fs::exists(&file).unwrap());
}

/// The shell limits how large a file `pinv` can write, so that writing fails half way.
#[cfg(unix)]
#[tokio::test]
async fn a_file_that_cannot_be_written_whole_is_removed() {
    let (pinv, service, _dir) = inventory().await;
    let item = AttachmentTarget::Item(ItemId(1));
    service
        .attach(item, "big", "text/plain", vec![b'x'; 100_000])
        .await
        .unwrap();
    let folder = folder(&[]);
    let file = path(&folder, "big");
    let command = pinv.command(&["attach", "get", "1", "--output", &file]);
    let command = command.as_std();
    let mut limited = tokio::process::Command::new("sh");
    limited
        .args(["-c", "trap '' XFSZ; ulimit -f 8; exec \"$@\"", "sh"])
        .arg(command.get_program())
        .args(command.get_args());
    for (name, value) in command.get_envs() {
        limited.env(name, value.unwrap());
    }

    let run = limited.output().await.unwrap();

    let stderr = String::from_utf8(run.stderr).unwrap();
    assert_eq!(run.status.code(), Some(1), "{stderr}");
    assert!(stderr.starts_with("error: cannot save to "), "{stderr}");
    assert!(!fs::exists(&file).unwrap());
}

/// A server whose attachment 1 has the record of a file with the text `four`, and that sends what
/// `content` returns.
async fn sending(content: impl Fn() -> &'static str + Clone + Send + Sync + 'static) -> String {
    let router = Router::new()
        .route(
            "/api/v1/attachments/1",
            get(async || {
                Json(json!({"id": 1, "entity_type": "item", "entity_id": 1,
                    "filename": "a.txt", "mime_type": "text/plain", "size_bytes": 4,
                    "sha256": "04efaf080f5a3e74e1c29d1ca6a48569382cbbcd324e8d59d2b83ef21c039f00",
                    "created_at": ""}))
            }),
        )
        .route(
            "/api/v1/attachments/1/content",
            get(async move || content()),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

#[tokio::test]
async fn a_file_that_differs_from_its_record_is_not_saved() {
    let folder = folder(&[]);
    let file = path(&folder, "a.txt");

    let whole = Pinv::new(&sending(|| "four").await);
    let run = whole.run(&["attach", "get", "1", "--output", "-"]).await;
    assert_eq!((run.code, run.stdout.as_str()), (Some(0), "four"));

    let cut = Pinv::new(&sending(|| "fou").await);
    for output in ["-", &file] {
        let run = cut.run(&["attach", "get", "1", "--output", output]).await;

        assert_eq!((run.code, run.stdout.as_str()), (Some(1), ""), "{output}");
        assert!(
            run.stderr.contains("damaged or incomplete"),
            "{}",
            run.stderr
        );
    }
    assert!(!fs::exists(&file).unwrap());
}

#[tokio::test]
async fn a_file_larger_than_its_record_is_not_saved() {
    let folder = folder(&[]);
    let file = path(&folder, "a.txt");
    let pinv = Pinv::new(&sending(|| "fourteen").await);

    let run = pinv
        .run(&["attach", "get", "1", "--output", &file, "--json"])
        .await;

    assert_eq!(run.code, Some(1), "{}", run.stderr);
    let error: Value = serde_json::from_str(&run.stderr).unwrap();
    assert_eq!(
        error,
        json!({
            "code": "unexpected_answer",
            "detail": "the answer is larger than the 4 bytes allowed for it",
        })
    );
    assert!(!fs::exists(&file).unwrap());
}

#[tokio::test]
async fn a_file_made_during_the_download_is_kept() {
    let folder = folder(&[]);
    let file = path(&folder, "a.txt");
    let taken = file.clone();
    let url = sending(move || {
        fs::write(&taken, "mine").unwrap();
        "four"
    });

    let run = Pinv::new(&url.await)
        .run(&["attach", "get", "1", "--output", &file])
        .await;

    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(fs::read(&file).unwrap(), b"mine");
}

#[tokio::test]
async fn standard_output_does_not_take_a_file_and_json() {
    // Nothing listens here, so a request would end with exit code 4.
    let pinv = Pinv::new("http://127.0.0.1:1");

    for options in [&["--json"][..], &["--dry-run"]] {
        let command = [&["attach", "get", "1", "--output", "-"], options].concat();
        let run = pinv.run(&command).await;

        assert_eq!(run.code, Some(2), "{options:?}: {}", run.stderr);
        assert!(run.stderr.starts_with("error: "), "{}", run.stderr);
        assert_eq!(run.stdout, "");
    }
}

#[tokio::test]
async fn a_deletion_needs_yes_and_a_dry_run_keeps_the_file() {
    let (pinv, service, _dir) = inventory().await;
    attach(&service, AttachmentTarget::Item(ItemId(1)), "a.txt").await;
    let delete = ["attach", "delete", "1"];

    let asked = pinv.run(&delete).await;
    let plan = json_of(&pinv, &[&delete[..], &["--dry-run"]].concat()).await;
    let kept = json_of(&pinv, &["attach", "list", "--item", "1"]).await;
    let deleted = json_of(&pinv, &[&delete[..], &["--yes"]].concat()).await;
    let gone = pinv.run(&[&delete[..], &["--dry-run"]].concat()).await;

    assert_eq!(asked.code, Some(2), "{}", asked.stderr);
    assert_eq!(
        plan["requests"],
        json!([{"method": "DELETE", "path": "/api/v1/attachments/1"}])
    );
    assert_eq!(kept["total"], 1);
    assert_eq!(deleted, json!({"deleted": 1}));
    assert_eq!(gone.code, Some(3), "{}", gone.stderr);
}
