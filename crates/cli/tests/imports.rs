mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::net::TcpListener;

use cli::{Pinv, json_of};
use common::{serve, serve_with};
use prince_inventory_server::ServerOptions;
use serde_json::json;
use tempfile::TempDir;

/// `pinv` against a fresh server with this limit on an archive.
async fn limited_to(max_import_bytes: u64) -> (Pinv, TempDir) {
    let options = ServerOptions {
        max_import_bytes,
        ..ServerOptions::default()
    };
    let (base, _service, dir) = serve_with(options).await;
    (Pinv::new(base.strip_suffix("/api/v1").unwrap()), dir)
}

/// `pinv` against a fresh, empty server.
async fn empty() -> (Pinv, TempDir) {
    let (base, _service, dir) = serve().await;
    (Pinv::new(base.strip_suffix("/api/v1").unwrap()), dir)
}

fn path(folder: &TempDir, name: &str) -> String {
    folder.path().join(name).to_str().unwrap().to_owned()
}

/// A file of `size` zero bytes, which takes no room on the disk.
fn zeros(folder: &TempDir, size: u64) -> String {
    let path = path(folder, "zeros");
    File::create(&path).unwrap().set_len(size).unwrap();
    path
}

#[tokio::test]
async fn an_exported_inventory_is_the_same_in_a_new_one() {
    let (pinv, _dir) = empty().await;
    let folder = tempfile::tempdir().unwrap();
    let photo: Vec<u8> = (0..=255).cycle().take(300_000).collect();
    fs::write(path(&folder, "photo.jpg"), &photo).unwrap();
    fs::write(path(&folder, "plan.txt"), "å").unwrap();
    let photo_path = path(&folder, "photo.jpg");
    let plan_path = path(&folder, "plan.txt");
    for command in [
        "field preset purchases",
        "field add item voltage --name Voltage --field-type integer --unit V",
        "field add item uses --name Uses --field-type choice --choice a --choice b --multi-choice true",
        "field add location floor --name Floor --field-type integer",
        "location add --name House --set floor=1",
        "location add --name Garage --parent-id 1 --description Cold",
        "location add --name Shelf --parent-id 2",
        "tag add tools",
        "tag add Loud",
        "tag add unused",
        "item add --name Drill --quantity 2 --location-id 3 --set voltage=18 --set uses=a \
         --set uses=b --tag tools --tag Loud",
        "item add --name Rope --tag tools",
        "item add --name Gone",
        "item edit 2 --archive",
        "item delete 3 --yes",
    ] {
        let run = pinv
            .run(&command.split_whitespace().collect::<Vec<_>>())
            .await;
        assert_eq!(run.code, Some(0), "{command}: {}", run.stderr);
    }
    for (file, owner) in [(&photo_path, "--item"), (&plan_path, "--location")] {
        json_of(&pinv, &["attach", "add", file, owner, "1"]).await;
    }
    let archive = path(&folder, "backup.tar.gz");
    json_of(
        &pinv,
        &["export", "--format", "archive", "--output", &archive],
    )
    .await;

    let (restored, _restored_dir) = empty().await;
    let answer = json_of(&restored, &["import", "archive", &archive]).await;

    assert_eq!(answer, json!({"restored": archive}));
    for command in [
        &["item", "get", "1"][..],
        &["item", "list", "--archived", "include"],
        &["location", "tree"],
        &["location", "list"],
        &["tag", "list"],
        &["field", "list"],
        &["attach", "list", "--item", "1"],
        &["attach", "list", "--location", "1"],
        // Every record as it is stored, with its timestamps.
        &["export", "--format", "json", "--output", "-"],
    ] {
        let (before, after) = (pinv.run(command).await, restored.run(command).await);
        assert_eq!(after.code, Some(0), "{command:?}: {}", after.stderr);
        assert_eq!(after.stdout, before.stdout, "{command:?}");
    }
    let copy = path(&folder, "copy.jpg");
    json_of(&restored, &["attach", "get", "1", "--output", &copy]).await;
    assert!(fs::read(&copy).unwrap() == photo, "the photo differs");
    let added = json_of(&restored, &["item", "add", "--name", "New"]).await;
    assert_eq!(added["id"], 4, "the ID of the deleted item is not reused");
}

#[tokio::test]
async fn an_archive_goes_only_into_an_empty_inventory() {
    let (pinv, _dir) = empty().await;
    let folder = tempfile::tempdir().unwrap();
    let archive = path(&folder, "empty.tar.gz");
    json_of(
        &pinv,
        &["export", "--format", "archive", "--output", &archive],
    )
    .await;

    let run = pinv.run(&["import", "archive", &archive]).await;

    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, format!("restored {archive}\n"));

    json_of(&pinv, &["tag", "add", "mine"]).await;

    let run = pinv.run(&["import", "archive", &archive]).await;

    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert_eq!(json_of(&pinv, &["tag", "list"]).await["total"], 1);
}

#[tokio::test]
async fn a_homebox_file_is_added_and_the_answer_says_what_was_left_out() {
    let (pinv, _dir) = empty().await;
    let folder = tempfile::tempdir().unwrap();
    let file = path(&folder, "homebox.csv");
    let csv = "HB.import_ref,HB.name,HB.location,HB.tags,HB.serial_number,Mi\u{200b}ne\n\
               r1,Saw,Home / Garage,tools,A1,x\n";
    fs::write(&file, csv).unwrap();

    let without = pinv
        .run(&["import", "homebox", &file, "--no-create-fields"])
        .await;
    let again = json_of(&pinv, &["import", "homebox", &file]).await;

    assert_eq!(
        without.stdout,
        "items added: 1\nitems skipped: 0\nlocations added: 2\ntags added: 1\n\
         fields added: homebox_ref\ncolumns left out: Mi\\u{200b}ne, HB.serial_number\n"
    );
    assert_eq!(
        (&again["items_added"], &again["items_skipped"]),
        (&json!(0), &json!(1))
    );

    let (other, _other_dir) = empty().await;
    json_of(&other, &["import", "homebox", &file]).await;
    let item = json_of(&other, &["item", "get", "1"]).await;
    assert_eq!(
        item["extra"],
        json!({"homebox_ref": "r1", "serial_number": "A1"})
    );
}

#[tokio::test]
async fn a_dry_run_shows_the_request_and_sends_nothing() {
    // Nothing listens here.
    let pinv = Pinv::new("http://127.0.0.1:1");
    let folder = tempfile::tempdir().unwrap();
    let file = zeros(&folder, 5);

    for (command, method, target, media_type) in [
        (
            &["import", "archive", &file][..],
            "PUT",
            "archive",
            "application/gzip",
        ),
        (
            &["import", "homebox", &file],
            "POST",
            "homebox?create_fields=true",
            "text/csv",
        ),
        (
            &["import", "homebox", &file, "--no-create-fields"],
            "POST",
            "homebox?create_fields=false",
            "text/csv",
        ),
    ] {
        let plan = json_of(&pinv, &[command, &["--dry-run"]].concat()).await;

        assert_eq!(
            plan["requests"],
            json!([{"method": method, "path": format!("/api/v1/import/{target}"),
                "body": {"mime_type": media_type, "size_bytes": 5}}])
        );
    }
}

#[tokio::test]
async fn what_is_not_a_file_is_refused_before_anything_is_sent() {
    let pinv = Pinv::new("http://127.0.0.1:1");
    let folder = tempfile::tempdir().unwrap();

    for file in [
        path(&folder, "missing"),
        folder.path().to_str().unwrap().to_owned(),
    ] {
        let run = pinv.run(&["import", "archive", &file]).await;

        assert_eq!(run.code, Some(1), "{}", run.stderr);
        assert!(run.stderr.contains("cannot read"), "{}", run.stderr);
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_named_pipe_is_refused_without_waiting_for_it() {
    let folder = tempfile::tempdir().unwrap();
    let pipe = path(&folder, "pipe");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let pinv = Pinv::new("http://127.0.0.1:1");
    let mut import = pinv.command(&["import", "archive", &pipe]);

    let run = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        import.kill_on_drop(true).output(),
    );

    let run = run.await.expect("no wait for a writer").unwrap();
    assert_eq!(run.status.code(), Some(1), "{run:?}");
}

#[tokio::test]
async fn the_size_goes_first_and_only_a_204_is_a_restore() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let pinv = Pinv::new(&format!("http://{}", listener.local_addr().unwrap()));
    let server = std::thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\nhello") {
            let mut part = [0; 1024];
            let read = connection.read(&mut part).unwrap();
            assert!(read > 0, "the request ended early");
            request.extend_from_slice(&part[..read]);
        }
        let page = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 5\r\n\r\nlogin";
        connection.write_all(page.as_bytes()).unwrap();
        String::from_utf8(request).unwrap()
    });
    let folder = tempfile::tempdir().unwrap();
    let file = path(&folder, "backup.tar.gz");
    fs::write(&file, "hello").unwrap();

    let run = pinv.run(&["import", "archive", &file]).await;

    assert_eq!((run.code, run.stdout.as_str()), (Some(1), ""));
    assert!(run.stderr.contains("login"), "{}", run.stderr);
    let request = server.join().unwrap().to_lowercase();
    assert!(request.contains("\r\ncontent-length: 5\r\n"), "{request}");
}

#[tokio::test]
async fn the_reason_of_an_early_refusal_is_told() {
    const SIZE: u64 = 64 * 1024 * 1024;
    let (pinv, _dir) = limited_to(SIZE - 1).await;
    let folder = tempfile::tempdir().unwrap();
    let file = zeros(&folder, SIZE);

    for (command, token, code, status) in [
        ("archive", None, 1, "HTTP 413"),
        ("homebox", None, 1, "HTTP 413"),
        ("archive", Some("pinv_wrong"), 4, "HTTP 401"),
    ] {
        let mut import = pinv.command(&["import", command, &file]);
        if let Some(token) = token {
            import.env("PINV_TOKEN", token);
        }
        let run = import.output().await.unwrap();

        let stderr = String::from_utf8(run.stderr).unwrap();
        assert_eq!(run.status.code(), Some(code), "{command}: {stderr}");
        assert!(stderr.contains(status), "{command}: {stderr}");
    }
}
