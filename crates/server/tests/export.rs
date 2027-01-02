mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
#[cfg(unix)]
use std::io::Write;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Request, header};
use common::archive::{database, inventory, read, sha256, temporary_files};
use common::{PASSWORD, TEST_KEY, add_person, problem, serve, service};
use flate2::read::GzDecoder;
#[cfg(unix)]
use prince_inventory_core::DeleteMode;
use prince_inventory_core::{
    AttachmentTarget, CommentTarget, EntityType, ItemDraft, ItemId, LocationDraft, PageRequest,
    ProblemDetails,
};
#[cfg(unix)]
use prince_inventory_server::ConnectionLimits;
use prince_inventory_server::db;
use prince_inventory_server::service::{Service, ServiceError};
use prince_inventory_server::{ServerOptions, build_router};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::AsyncReadExt;
#[cfg(unix)]
use tokio::io::AsyncWriteExt;
#[cfg(unix)]
use tokio::net::{TcpListener, TcpStream};
#[cfg(unix)]
use tokio::sync::oneshot;
#[cfg(unix)]
use tokio::task::JoinHandle;
use tower::ServiceExt;

/// Every record of the inventory, as the service reads it, in the form of `inventory.json`.
async fn records(service: &Service) -> Value {
    let all = PageRequest::default();
    let mut fields = service.list_fields(EntityType::Item).await.unwrap();
    fields.extend(service.list_fields(EntityType::Location).await.unwrap());
    let locations = service.list_locations(all).await.unwrap().items;
    let mut tags = service.list_tags(all).await.unwrap().items;
    tags.sort_by_key(|tag| tag.id.0);
    let mut items = Vec::new();
    let mut attachments = Vec::new();
    let mut comments = Vec::new();
    for item in service
        .list_items(&Default::default(), all)
        .await
        .unwrap()
        .items
    {
        let mut tag_ids: Vec<i64> = service
            .item_tags(item.id)
            .await
            .unwrap()
            .iter()
            .map(|tag| tag.id.0)
            .collect();
        tag_ids.sort_unstable();
        let mut archived = json!(item);
        archived["tag_ids"] = json!(tag_ids);
        items.push(archived);
    }
    for id in 1..=2 {
        let id = prince_inventory_core::AttachmentId(id);
        let mut archived = json!(service.get_attachment(id).await.unwrap());
        archived["position"] = json!(null);
        attachments.push(archived);
    }
    for id in 1..=2 {
        let id = prince_inventory_core::CommentId(id);
        comments.push(service.get_comment(id).await.unwrap());
    }
    json!({
        "format": "prince-inventory",
        "version": 6,
        "last_ids": {"item": 2, "location": 2, "tag": 2, "attachment": 2, "comment": 3},
        "people": [],
        "fields": fields,
        "locations": locations,
        "tags": tags,
        "items": items,
        "attachments": attachments,
        "comments": comments,
    })
}

#[tokio::test]
async fn inventory_json_holds_every_record_in_its_order_and_leaves_no_file() {
    let (service, dir) = inventory().await;

    let export = service.export_inventory().await.unwrap();

    assert_eq!(temporary_files(&dir), 1);
    let content = String::from_utf8(read(export).await).unwrap();
    assert_eq!(temporary_files(&dir), 0);
    let document: Value = serde_json::from_str(&content).unwrap();
    assert_eq!(document, records(&service).await);
    let members = [
        "format",
        "version",
        "last_ids",
        "people",
        "fields",
        "locations",
        "tags",
        "items",
        "attachments",
        "comments",
    ];
    let places = members.map(|member| content.find(&format!("\"{member}\":")).unwrap());
    assert!(places.is_sorted(), "{places:?}");
}

#[tokio::test]
async fn every_person_is_listed_with_nothing_to_sign_in_with() {
    let (service, dir) = inventory().await;
    service.set_first_person("Ann", PASSWORD).await.unwrap();
    let bo = add_person(dir.path(), "Bo").await;
    sqlx::query("UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z' WHERE id = ?")
        .bind(bo.0)
        .execute(&database(&dir).await)
        .await
        .unwrap();
    let target = CommentTarget::Item(ItemId(1));
    let comment = service.create_comment_by(Some(bo), target, "Oiled");
    comment.await.unwrap();

    let content = read(service.export_inventory().await.unwrap()).await;

    let content = String::from_utf8(content).unwrap();
    let document: Value = serde_json::from_str(&content).unwrap();
    let ann = json!({"id": 1, "name": "Ann", "removed": false});
    let bo = json!({"id": bo.0, "name": "Bo", "removed": true});
    assert_eq!(document["people"], json!([ann, bo]));
    assert_eq!(document["comments"][2]["author"], bo);
    for secret in ["password", "token", "secret"] {
        assert!(!content.contains(secret), "{secret} is in {content}");
    }
}

#[tokio::test]
async fn an_empty_inventory_has_no_records_and_no_last_ids() {
    let (service, _dir) = service().await;

    let content = read(service.export_inventory().await.unwrap()).await;

    let document: Value = serde_json::from_slice(&content).unwrap();
    assert_eq!(
        document["last_ids"],
        json!({"item": 0, "location": 0, "tag": 0, "attachment": 0, "comment": 0})
    );
    for kind in [
        "people",
        "fields",
        "locations",
        "tags",
        "items",
        "attachments",
        "comments",
    ] {
        assert_eq!(document[kind], json!([]), "{kind}");
    }
}

#[tokio::test]
async fn more_records_than_one_page_are_all_written_with_their_tags() {
    let (service, dir) = service().await;
    let tag = service.create_tag("spare").await.unwrap();
    let pool = database(&dir).await;
    sqlx::raw_sql(
        "WITH RECURSIVE n (id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM n WHERE id < 1201) \
         INSERT INTO items (name) SELECT 'screw ' || id FROM n; \
         INSERT INTO item_tags (item_id, tag_id) SELECT id, 1 FROM items WHERE id % 2 = 0; \
         DELETE FROM items WHERE id BETWEEN 400 AND 700;",
    )
    .execute(&pool)
    .await
    .unwrap();
    // Gives the rows written here their codes, as at a start of the server.
    db::migrate(&pool).await.unwrap();

    let content = read(service.export_inventory().await.unwrap()).await;

    let document: Value = serde_json::from_slice(&content).unwrap();
    let items = document["items"].as_array().unwrap();
    assert_eq!(items.len(), 900);
    for (item, id) in items.iter().zip((1..400).chain(701..)) {
        assert_eq!(item["id"], id);
        let tag_ids = if id % 2 == 0 { vec![tag.id] } else { vec![] };
        assert_eq!(item["tag_ids"], json!(tag_ids));
    }
}

#[tokio::test]
async fn a_record_a_restore_would_refuse_is_named() {
    for (damage, record) in [
        ("UPDATE items SET name = ' drill' WHERE id = 1", "item 1"),
        (
            "UPDATE attachments SET filename = 'a/b' WHERE id = 2",
            "attachment 2",
        ),
        (
            "UPDATE comments SET body = ' lead' WHERE id = 1",
            "comment 1",
        ),
        (
            "UPDATE locations SET parent_id = 9 WHERE id = 1",
            "location 1",
        ),
        (
            "UPDATE extra_field_definitions SET default_value = 'x' WHERE entity_type = 'item'",
            "item field 'serial'",
        ),
        (
            "UPDATE extra_field_definitions SET key = CAST(X'ff' AS TEXT) WHERE entity_type = 'item'",
            "item field",
        ),
        (
            "UPDATE sqlite_sequence SET seq = 0 WHERE name = 'tags'",
            "tag 1",
        ),
        (
            "UPDATE sqlite_sequence SET seq = 'x' WHERE name = 'tags'",
            "last tag ID",
        ),
    ] {
        let (service, dir) = inventory().await;
        let pool = database(&dir).await;
        let damage = format!("PRAGMA foreign_keys = OFF; {damage}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(damage))
            .execute(&pool)
            .await
            .unwrap();

        let refused = service.export_inventory().await.unwrap_err();

        let ServiceError::DamagedData(error) = refused else {
            panic!("{record}: {refused}");
        };
        assert_eq!(error.record, record);
        assert_eq!(temporary_files(&dir), 0);
    }
}

/// The entries of an archive in their order, each a regular file that says nothing but its size.
fn entries(archive: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = tar::Archive::new(GzDecoder::new(archive));
    let entries = archive.entries().unwrap().raw(true);
    entries
        .map(|entry| {
            let mut entry = entry.unwrap();
            let header = entry.header();
            assert_eq!(header.entry_type(), tar::EntryType::Regular);
            assert_eq!(header.mode().unwrap(), 0o600);
            let owner = (header.uid().unwrap(), header.gid().unwrap());
            assert_eq!(owner, (0, 0));
            assert_eq!(header.mtime().unwrap(), 0);
            assert_eq!(header.username().unwrap(), Some(""));
            assert_eq!(header.groupname().unwrap(), Some(""));
            let name = entry.path().unwrap().to_str().unwrap().to_owned();
            let mut content = Vec::new();
            entry.read_to_end(&mut content).unwrap();
            (name, content)
        })
        .collect()
}

#[tokio::test]
async fn an_archive_holds_the_inventory_then_each_file_once() {
    let (service, dir) = inventory().await;
    let target = AttachmentTarget::Item(prince_inventory_core::ItemId(1));
    service
        .attach(target, "b.txt", "text/plain", "warranty".into())
        .await
        .unwrap();

    let archive = read(service.export_archive().await.unwrap()).await;

    let entries = entries(&archive);
    assert_eq!(entries[0].0, "inventory.json");
    let json = read(service.export_inventory().await.unwrap()).await;
    assert_eq!(entries[0].1, json);
    let files: BTreeMap<String, String> = ["manual", "warranty"]
        .map(|content| (format!("attachments/{}", sha256(content)), content.into()))
        .into();
    let packed: Vec<(String, String)> = entries[1..]
        .iter()
        .map(|(name, content)| (name.clone(), String::from_utf8(content.clone()).unwrap()))
        .collect();
    assert_eq!(packed, files.into_iter().collect::<Vec<_>>());
    assert_eq!(temporary_files(&dir), 0);
    let again = read(service.export_archive().await.unwrap()).await;
    assert_eq!(again, archive);
}

#[tokio::test]
async fn a_file_that_is_not_what_its_attachment_says_is_named() {
    for (content, size, record, reason) in [
        (None, 6, "attachment 1", "missing"),
        (Some("manua"), 6, "attachment 1", "5 bytes, not 6"),
        (Some("manuaL"), 6, "attachment 1", "digest"),
        (Some("manual"), 7, "attachment 2", "6 bytes, not 7"),
    ] {
        let (service, dir) = inventory().await;
        let blob = dir.path().join("attachments").join(sha256("manual"));
        fs::remove_file(&blob).unwrap();
        if let Some(content) = content {
            fs::write(&blob, content).unwrap();
        }
        let pool = database(&dir).await;
        sqlx::query("UPDATE attachments SET size_bytes = ? WHERE id = 2")
            .bind(size)
            .execute(&pool)
            .await
            .unwrap();

        let refused = service.export_archive().await.unwrap_err();

        let ServiceError::DamagedData(error) = refused else {
            panic!("{reason}: {refused}");
        };
        assert_eq!(error.record, record);
        assert!(error.reason.contains(reason), "{error}");
        assert_eq!(temporary_files(&dir), 0);
    }
}

/// An attachment whose empty file is a named pipe, so that an export waits at it until the test
/// opens the pipe to write and closes it again.
#[cfg(unix)]
async fn pipe(service: &Service, dir: &TempDir) -> std::path::PathBuf {
    let item = service.create_item(&ItemDraft::new("pipe")).await.unwrap();
    let target = AttachmentTarget::Item(item.id);
    service
        .attach(target, "empty", "text/plain", Vec::new())
        .await
        .unwrap();
    let path = dir.path().join("attachments").join(sha256(""));
    fs::remove_file(&path).unwrap();
    make_pipe(&path);
    path
}

#[cfg(unix)]
fn make_pipe(path: &std::path::Path) {
    let made = std::process::Command::new("mkfifo").arg(path).status();
    assert!(made.unwrap().success());
}

/// Returns once the export has come to its files and something has opened the pipe to read it.
// Not the opening alone: another program that looks at new files opens the pipe too.
#[cfg(unix)]
async fn reached(pipe: &std::path::Path) -> fs::File {
    let attachments = pipe.parent().unwrap();
    let packing = async {
        while !packs_files(attachments) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(20), packing).await;
    waited.expect("the export to come to its files");
    let pipe = pipe.to_owned();
    let (opened, open) = tokio::sync::oneshot::channel();
    // Not a task: the runtime waits for its blocking tasks, and nobody may ever read the pipe.
    std::thread::spawn(move || opened.send(fs::File::options().write(true).open(pipe)));
    let waited = tokio::time::timeout(Duration::from_secs(20), open).await;
    waited.expect("the export to read").unwrap().unwrap()
}

/// Whether the archive is begun and the `inventory.json` that goes into it first is gone.
#[cfg(unix)]
fn packs_files(attachments: &std::path::Path) -> bool {
    let entries = fs::read_dir(attachments).unwrap();
    let paths = entries.map(|entry| entry.unwrap().path());
    let temporary: Vec<_> = paths
        .filter(|path| path.extension().is_some_and(|extension| extension == "tmp"))
        .collect();
    // Either file can be gone by the time it is read.
    matches!(&temporary[..], [only] if fs::read(only).is_ok_and(|read| read.starts_with(b"\x1f\x8b")))
}

/// Content whose file an archive holds after the empty one, as files are in digest order.
#[cfg(unix)]
fn packed_after_empty(name: &str) -> String {
    (0..)
        .map(|number| format!("{name} {number}"))
        .find(|content| sha256(content) > sha256(""))
        .unwrap()
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_file_deleted_during_an_export_is_in_the_archive_and_gone_afterwards() {
    let (service, dir) = service().await;
    let pipe = pipe(&service, &dir).await;
    let content = packed_after_empty("later");
    let target = AttachmentTarget::Item(prince_inventory_core::ItemId(1));
    let later = service
        .attach(target, "a", "text/plain", content.clone().into())
        .await
        .unwrap();
    let blob = dir.path().join("attachments").join(sha256(&content));
    let exporting = service.clone();
    let export = tokio::spawn(async move { exporting.export_archive().await });
    let writer = reached(&pipe).await;

    service.delete_attachment(later.id).await.unwrap();
    assert!(blob.exists());
    drop(writer);

    let archive = read(export.await.unwrap().unwrap()).await;
    assert_eq!(entries(&archive)[2].1, content.as_bytes());
    assert!(!blob.exists());
    let pool = database(&dir).await;
    let pending = sqlx::query("SELECT sha256 FROM pending_blobs");
    assert!(pending.fetch_all(&pool).await.unwrap().is_empty());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn uploads_and_deletions_during_an_export_change_the_files_but_not_the_archive() {
    let (service, dir) = service().await;
    let pipe = pipe(&service, &dir).await;
    let [of_item, of_location, again] = ["of item", "of location", "again"].map(packed_after_empty);
    let attach = async |target, content: &str| {
        let content = content.to_owned().into();
        service.attach(target, "a", "text/plain", content).await
    };
    let item = service.create_item(&ItemDraft::new("saw")).await.unwrap();
    let location = LocationDraft::new("Shelf");
    let location = service.create_location(&location).await.unwrap();
    let on_item = AttachmentTarget::Item(item.id);
    attach(on_item, &of_item).await.unwrap();
    attach(on_item, &again).await.unwrap();
    let on_location = AttachmentTarget::Location(location.id);
    attach(on_location, &of_location).await.unwrap();
    let exporting = service.clone();
    let export = tokio::spawn(async move { exporting.export_archive().await });
    let writer = reached(&pipe).await;

    service.delete_item(item.id).await.unwrap();
    let mode = DeleteMode::RefuseIfNotEmpty;
    service.delete_location(location.id, mode).await.unwrap();
    let on_first = AttachmentTarget::Item(prince_inventory_core::ItemId(1));
    attach(on_first, &again).await.unwrap();
    attach(on_first, "new").await.unwrap();
    attach(on_item, "refused").await.unwrap_err();
    drop(writer);

    let archive = read(export.await.unwrap().unwrap()).await;
    let mut packed: Vec<String> = entries(&archive)[2..]
        .iter()
        .map(|(_, content)| String::from_utf8(content.clone()).unwrap())
        .collect();
    packed.sort();
    let mut expected = [of_item.clone(), of_location.clone(), again.clone()];
    expected.sort();
    assert_eq!(packed, expected);
    let stored = |content: &str| {
        let path = dir.path().join("attachments").join(sha256(content));
        path.exists()
    };
    assert!(stored(&again) && stored("new"));
    assert!(!stored(&of_item) && !stored(&of_location) && !stored("refused"));
}

/// A pipe at the first file of an export and one at its last, so that an export that goes on
/// past the first waits again.
#[cfg(unix)]
async fn two_pipes(service: &Service, dir: &TempDir) -> (std::path::PathBuf, std::path::PathBuf) {
    let first = pipe(service, dir).await;
    let target = AttachmentTarget::Item(prince_inventory_core::ItemId(1));
    let second = service.attach(target, "last", "text/plain", "last".into());
    let second = second.await.unwrap();
    let digest = "f".repeat(64);
    let last = dir.path().join("attachments").join(&digest);
    make_pipe(&last);
    let pool = database(dir).await;
    sqlx::query("UPDATE attachments SET sha256 = ?, size_bytes = 0 WHERE id = ?")
        .bind(digest)
        .bind(second.id.0)
        .execute(&pool)
        .await
        .unwrap();
    (first, last)
}

/// Waits until `ended`, and if the export waits at the `last` pipe instead, lets it go and fails.
#[cfg(unix)]
async fn ended_without_reaching(last: &std::path::Path, ended: impl Fn() -> bool) {
    let waiting = async {
        while !ended() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    if tokio::time::timeout(Duration::from_secs(10), waiting)
        .await
        .is_err()
    {
        drop(reached(last).await);
        panic!("the export went on to its last file");
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_export_nobody_waits_for_stops_at_the_next_file_and_lets_files_go() {
    let (service, dir) = service().await;
    let (first, last) = two_pipes(&service, &dir).await;
    let target = AttachmentTarget::Item(prince_inventory_core::ItemId(1));
    let attachment = service.attach(target, "a", "text/plain", "deleted".into());
    let attachment = attachment.await.unwrap();
    let deleted = dir.path().join("attachments").join(sha256("deleted"));
    let exporting = service.clone();
    let export = tokio::spawn(async move { exporting.export_archive().await });
    let writer = reached(&first).await;
    service.delete_attachment(attachment.id).await.unwrap();
    // Asserted last: a failure before the second pipe is dealt with would leave a reader on it.
    let kept = deleted.exists();

    export.abort();
    assert!(export.await.unwrap_err().is_cancelled());
    drop(writer);

    ended_without_reaching(&last, || !deleted.exists() && temporary_files(&dir) == 0).await;
    assert!(kept);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_export_nobody_waits_for_stops_within_a_file() {
    let (service, dir) = service().await;
    let (first, last) = two_pipes(&service, &dir).await;
    let exporting = service.clone();
    let export = tokio::spawn(async move { exporting.export_archive().await });
    let mut writer = reached(&first).await;

    export.abort();
    assert!(export.await.unwrap_err().is_cancelled());
    // The file has no end while the pipe is open. Fails if the export has stopped already.
    let _ = writer.write_all(b"more");

    ended_without_reaching(&last, || temporary_files(&dir) == 0).await;
}

async fn post(base: &str, query: &str) -> reqwest::Response {
    let url = format!("{base}/export{query}");
    common::http().post(url).send().await.unwrap()
}

#[tokio::test]
async fn each_format_is_answered_as_a_file_to_save() {
    let (base, service, dir) = serve().await;
    service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let pool = database(&dir).await;
    let today = async || -> String {
        let today = sqlx::query_scalar("SELECT date('now')");
        today.fetch_one(&pool).await.unwrap()
    };

    for (format, content_type, extension) in [
        ("archive", "application/gzip", "tar.gz"),
        ("json", "application/json", "json"),
        ("csv", "text/csv; charset=utf-8", "csv"),
    ] {
        let before = today().await;
        let answer = post(&base, &format!("?format={format}")).await;
        let after = today().await;

        assert_eq!(answer.status(), 200);
        assert_eq!(answer.headers()["content-type"], content_type);
        let name = answer.headers()["content-disposition"].to_str().unwrap();
        let on = |day| format!("attachment; filename=\"prince-inventory-{day}.{extension}\"");
        // Midnight can pass in between.
        assert!(name == on(before) || name == on(after), "{name}");
        let length = answer.content_length().unwrap();
        let content = answer.bytes().await.unwrap();
        assert_eq!(content.len() as u64, length);
        let json = match format {
            "archive" => entries(&content).remove(0).1,
            "json" => content.to_vec(),
            _ => {
                let csv = String::from_utf8(content.to_vec()).unwrap();
                assert!(csv.contains("\r\n1,drill,"), "{csv}");
                continue;
            }
        };
        let document: Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(document["items"][0]["name"], "drill");
    }
}

#[tokio::test]
async fn a_format_is_required_and_no_other_parameter_is_taken() {
    let (base, _service, _dir) = serve().await;

    for query in ["", "?format=xml", "?format=json&compress=1"] {
        problem(post(&base, query).await, 400, "invalid_request").await;
    }
}

#[tokio::test]
async fn an_export_for_another_site_is_refused() {
    let (base, service, _dir) = serve().await;
    service.set_first_password(common::PASSWORD).await.unwrap();
    let session = service.start_session().await.unwrap();

    let request = reqwest::Client::new()
        .post(format!("{base}/export?format=json"))
        .header("cookie", format!("pinv_session={session}"))
        .header("sec-fetch-site", "cross-site");

    problem(request.send().await.unwrap(), 403, "cross_site_request").await;
}

#[tokio::test]
async fn damaged_data_is_refused_by_the_name_of_the_record() {
    let (base, service, dir) = serve().await;
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    let target = AttachmentTarget::Item(item.id);
    let attached = service.attach(target, "a", "text/plain", "manual".into());
    attached.await.unwrap();
    fs::remove_file(dir.path().join("attachments").join(sha256("manual"))).unwrap();

    let answer = post(&base, "?format=archive").await;

    let refused = problem(answer, 409, "damaged_data").await;
    assert_eq!(refused.detail, "attachment 1: its file is missing");
}

fn export_request(format: &str) -> Request<Body> {
    Request::post(format!("/api/v1/export?format={format}"))
        .header(header::HOST, "localhost")
        .header(header::AUTHORIZATION, format!("Bearer {TEST_KEY}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn the_next_export_waits_until_the_answer_of_the_last_is_gone() {
    let (service, dir) = service().await;
    let router = build_router(service, ServerOptions::default());
    let export = || router.clone().oneshot(export_request("json"));

    let first = export().await.unwrap();
    let second = export().await.unwrap();

    assert_eq!(second.status(), 503);
    assert_eq!(second.headers()["retry-after"], "5");
    let body = to_bytes(second.into_body(), usize::MAX).await.unwrap();
    let refused: ProblemDetails = serde_json::from_slice(&body).unwrap();
    assert_eq!(refused.code, "busy");
    drop(first);
    assert_eq!(temporary_files(&dir), 0);
    assert_eq!(export().await.unwrap().status(), 200);
}

const HOUR: Duration = Duration::from_secs(60 * 60);

#[tokio::test]
async fn an_answer_not_taken_within_the_hour_is_cut_off() {
    let (service, dir) = service().await;
    let router = build_router(service, ServerOptions::default());
    let export = || router.clone().oneshot(export_request("json"));
    let slow = export().await.unwrap();

    // Paused any sooner, the clock would also run past the database's time limits.
    tokio::time::pause();
    tokio::time::sleep(HOUR - Duration::from_secs(60)).await;
    assert_eq!(temporary_files(&dir), 1);
    tokio::time::sleep(Duration::from_secs(61)).await;
    assert_eq!(temporary_files(&dir), 0);
    tokio::time::resume();

    assert_eq!(export().await.unwrap().status(), 200);
    to_bytes(slow.into_body(), usize::MAX).await.unwrap_err();
}

#[test]
fn a_reader_that_waits_for_the_disk_is_told_that_the_hour_is_over() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let (service, _dir) = service().await;
        let router = build_router(service, ServerOptions::default());
        let answer = router.oneshot(export_request("json")).await.unwrap();
        // Takes the only thread that files are read on.
        let (release, released) = std::sync::mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || released.recv());
        let reader = tokio::spawn(to_bytes(answer.into_body(), usize::MAX));
        tokio::task::yield_now().await;

        tokio::time::pause();
        tokio::time::advance(HOUR + Duration::from_secs(1)).await;
        tokio::time::resume();

        let read = tokio::time::timeout(Duration::from_secs(10), reader).await;
        drop(release);
        read.expect("the reader to be woken").unwrap().unwrap_err();
    });
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn an_export_not_written_within_the_hour_is_given_up() {
    let (service, dir) = service().await;
    let (first, last) = two_pipes(&service, &dir).await;
    let router = build_router(service, ServerOptions::default());
    let mut answer = tokio::spawn(router.clone().oneshot(export_request("archive")));
    let writer = reached(&first).await;

    tokio::time::pause();
    tokio::time::advance(HOUR + Duration::from_secs(1)).await;
    tokio::time::resume();
    let answered = tokio::time::timeout(Duration::from_secs(10), &mut answer).await;
    if answered.is_err() {
        // Ends the work before the pipe lets it go on to the next, where the test would hang.
        answer.abort();
        let _ = answer.await;
    }
    let next = router.oneshot(export_request("json")).await.unwrap();
    let status = next.status().as_u16();
    drop(next);
    // The work can have ended before it read the pipe. Its files are gone then.
    let has_ended = temporary_files(&dir) == 0;
    drop(writer);

    assert_eq!(answered.unwrap().unwrap().unwrap().status(), 500);
    let expected: &[u16] = if has_ended { &[200, 503] } else { &[503] };
    assert!(expected.contains(&status), "{status}, ended: {has_ended}");
    ended_without_reaching(&last, || temporary_files(&dir) == 0).await;
}

/// Serves the API and sends an export request, whose answer the test can stop waiting for.
#[cfg(unix)]
async fn request_of_a_server(
    service: &Service,
) -> (TcpStream, oneshot::Sender<()>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = build_router(service.clone(), ServerOptions::default());
    let limits = ConnectionLimits {
        shutdown_timeout: Duration::from_millis(100),
        ..ConnectionLimits::default()
    };
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(prince_inventory_server::serve(
        listener,
        router,
        limits,
        async {
            let _ = stopped.await;
        },
    ));
    let mut connection = TcpStream::connect(address).await.unwrap();
    let request = format!(
        "POST /api/v1/export?format=archive HTTP/1.1\r\nHost: localhost\r\n\
         Authorization: Bearer {TEST_KEY}\r\nContent-Length: 0\r\n\r\n"
    );
    connection.write_all(request.as_bytes()).await.unwrap();
    (connection, stop, server)
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_export_ends_when_its_client_hangs_up() {
    let (service, dir) = service().await;
    let (first, last) = two_pipes(&service, &dir).await;
    let (mut connection, _stop, _server) = request_of_a_server(&service).await;
    let writer = reached(&first).await;

    connection.shutdown().await.unwrap();
    // The server closes too, once it has dropped the request.
    let mut answer = Vec::new();
    connection.read_to_end(&mut answer).await.unwrap();
    drop(writer);

    ended_without_reaching(&last, || temporary_files(&dir) == 0).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_export_ends_when_the_server_stops() {
    let (service, dir) = service().await;
    let (first, last) = two_pipes(&service, &dir).await;
    let (_connection, stop, server) = request_of_a_server(&service).await;
    let writer = reached(&first).await;

    stop.send(()).unwrap();
    server.await.unwrap();
    drop(writer);

    ended_without_reaching(&last, || temporary_files(&dir) == 0).await;
}
