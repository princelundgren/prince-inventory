mod cli;
#[path = "../../server/tests/common/mod.rs"]
mod common;

use std::fs;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use cli::{Pinv, json_of};
use common::serve;
use prince_inventory_core::ItemDraft;
use serde_json::{Value, json};
use tempfile::TempDir;

/// `pinv` against a fresh server with one item.
async fn inventory() -> (Pinv, TempDir) {
    let (base, service, dir) = serve().await;
    service.create_item(&ItemDraft::new("Drill")).await.unwrap();
    (Pinv::new(base.strip_suffix("/api/v1").unwrap()), dir)
}

/// The names in `folder`.
fn names(folder: &TempDir) -> Vec<String> {
    let entries = fs::read_dir(folder.path()).unwrap();
    let name = |entry: fs::DirEntry| entry.file_name().into_string().unwrap();
    entries.map(|entry| name(entry.unwrap())).collect()
}

fn export_to<'a>(format: &'a str, output: &'a Path) -> [&'a str; 5] {
    let output = output.to_str().unwrap();
    ["export", "--format", format, "--output", output]
}

/// A server that does `first` when a request comes, sends `answer` and hangs up.
fn answering(answer: &'static str, first: impl FnOnce() + Send + 'static) -> Pinv {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut connection, _) = listener.accept().unwrap();
        let _ = connection.read(&mut [0; 4096]);
        first();
        connection.write_all(answer.as_bytes()).unwrap();
    });
    Pinv::new(&url)
}

#[tokio::test]
async fn each_format_is_saved_as_the_server_sends_it() {
    let (pinv, _dir) = inventory().await;
    let folder = tempfile::tempdir().unwrap();

    for (format, start) in [
        ("archive", &b"\x1f\x8b"[..]),
        ("json", b"{\"format\":"),
        ("csv", b"\xef\xbb\xbfid,name,"),
    ] {
        let output = folder.path().join(format);
        let answer = json_of(&pinv, &export_to(format, &output)).await;

        let saved = fs::read(&output).unwrap();
        assert!(saved.starts_with(start), "{format}: {saved:?}");
        assert_eq!(answer, json!({"output": output, "size_bytes": saved.len()}));
    }
    assert_eq!(names(&folder).len(), 3, "{:?}", names(&folder));
}

#[tokio::test]
async fn a_name_alone_is_saved_in_the_current_folder() {
    let (pinv, _dir) = inventory().await;
    let folder = tempfile::tempdir().unwrap();

    let mut command = pinv.command(&export_to("csv", Path::new("items.csv")));
    let run = command.current_dir(folder.path()).output().await.unwrap();

    let size = fs::metadata(folder.path().join("items.csv")).unwrap().len();
    assert_eq!(
        String::from_utf8(run.stdout).unwrap(),
        format!("saved items.csv ({size} bytes)\n")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_owner_can_read_a_saved_export() {
    use std::os::unix::fs::PermissionsExt as _;

    let (pinv, _dir) = inventory().await;
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("backup.tar.gz");

    pinv.run(&export_to("archive", &output)).await;

    let mode = fs::metadata(&output).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[tokio::test]
async fn a_dash_sends_the_export_to_standard_output() {
    let (pinv, _dir) = inventory().await;
    let to_stdout = export_to("json", Path::new("-"));

    let run = pinv.run(&to_stdout).await;

    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""));
    let inventory: Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(inventory["items"][0]["name"], "Drill");
    for option in ["--json", "--dry-run"] {
        let run = pinv.run(&[&to_stdout[..], &[option]].concat()).await;
        assert_eq!((run.code, run.stdout.as_str()), (Some(2), ""), "{option}");
    }
}

#[tokio::test]
async fn a_reader_of_standard_output_that_goes_away_is_an_error() {
    let (closed, wait_until_closed) = std::sync::mpsc::channel();
    let answer = "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Length: 2\r\n\r\nid";
    let pinv = answering(answer, move || wait_until_closed.recv().unwrap());
    let mut command = pinv.command(&export_to("csv", Path::new("-")));
    let piped = std::process::Stdio::piped;
    let mut run = command.stdout(piped()).stderr(piped()).spawn().unwrap();

    drop(run.stdout.take());
    closed.send(()).unwrap();

    let run = run.wait_with_output().await.unwrap();
    let stderr = String::from_utf8(run.stderr).unwrap();
    assert_eq!(run.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("standard output"), "{stderr}");
}

#[tokio::test]
async fn an_export_sent_in_chunks_is_saved_whole() {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("items.csv");
    let answer = "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\n\
                  Transfer-Encoding: Chunked\r\n\r\n2\r\nid\r\n1\r\n,\r\n0\r\n\r\n";

    let run = answering(answer, || ())
        .run(&export_to("csv", &output))
        .await;

    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(fs::read(&output).unwrap(), b"id,");
}

#[tokio::test]
async fn a_file_that_exists_is_not_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("items.csv");
    fs::write(&output, "mine").unwrap();
    // Nothing listens here: the export is not even asked for.
    let before = Pinv::new("http://127.0.0.1:1");

    let run = before.run(&export_to("csv", &output)).await;

    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.stderr.contains("already"), "{}", run.stderr);

    let late = folder.path().join("late.csv");
    let made: PathBuf = late.clone();
    let answer = "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Length: 2\r\n\r\nid";
    let during = answering(answer, move || fs::write(made, "mine").unwrap());

    let run = during.run(&export_to("csv", &late)).await;

    assert_eq!(run.code, Some(1), "{}", run.stderr);
    for file in [&output, &late] {
        assert_eq!(fs::read(file).unwrap(), b"mine");
    }
    assert_eq!(names(&folder).len(), 2, "{:?}", names(&folder));
}

#[tokio::test]
async fn an_export_that_fails_leaves_no_file() {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("items.csv");

    for (answer, code) in [
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Length: 9\r\n\r\nid",
            4,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\n\r\nhi",
            1,
        ),
        ("HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\n\r\nid", 1),
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nTransfer-Encoding: chunked\r\n\r\n\
             2\r\nid\r\n",
            4,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nTransfer-Encoding: identity\r\n\r\nid",
            1,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nTransfer-Encoding: identity\r\n\
             Content-Length: 9\r\n\r\nid",
            1,
        ),
        (
            "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Length: 0\r\n\r\n",
            1,
        ),
        (
            "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n",
            1,
        ),
    ] {
        let run = answering(answer, || ())
            .run(&export_to("csv", &output))
            .await;

        assert_eq!(run.code, Some(code), "{answer}: {}", run.stderr);
        assert_eq!(names(&folder), [""; 0], "{answer}");
    }
}
