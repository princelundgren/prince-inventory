mod common;

use std::fs;
use std::time::Duration;

use common::service;
use prince_inventory_core::{
    AttachmentId, AttachmentTarget, DeleteMode, ItemDraft, ItemId, LocationDraft, PageRequest,
    ValidationError,
};
use prince_inventory_server::db;
use prince_inventory_server::service::{Entity, Service, ServiceError};
use tempfile::TempDir;

const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn blobs(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.path().join("attachments"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != ".lock")
        .collect();
    names.sort();
    names
}

/// Starts the operation and drops it, as a caller that stops waiting would.
async fn poll_once_and_drop<F: Future>(operation: F) {
    tokio::select! {
        biased;
        _ = operation => panic!("finished on the first poll"),
        () = std::future::ready(()) => {}
    }
}

async fn item(service: &Service) -> AttachmentTarget {
    let item = service.create_item(&ItemDraft::new("drill")).await.unwrap();
    AttachmentTarget::Item(item.id)
}

async fn attach(service: &Service, target: AttachmentTarget, content: &str) -> AttachmentId {
    let attachment = service
        .attach(target, "note.txt", "text/plain", content.into())
        .await
        .unwrap();
    attachment.id
}

#[tokio::test]
async fn stores_content_once_under_its_digest_until_the_last_reference_goes() {
    let (service, dir) = service().await;
    let target = item(&service).await;

    let first = attach(&service, target, "abc").await;
    let second = attach(&service, target, "abc").await;

    assert_eq!(blobs(&dir), [ABC_SHA256]);
    let listed = service
        .list_attachments(target, PageRequest::default())
        .await
        .unwrap()
        .items;
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0], service.get_attachment(first).await.unwrap());
    assert_eq!(listed[0].target, target);
    assert_eq!(listed[0].sha256.as_str(), ABC_SHA256);
    assert_eq!(listed[0].filename.as_str(), "note.txt");
    assert_eq!(listed[0].size_bytes, 3);
    assert_eq!(service.read_attachment(second).await.unwrap(), b"abc");

    service.delete_attachment(first).await.unwrap();
    assert_eq!(blobs(&dir), [ABC_SHA256]);
    service.delete_attachment(second).await.unwrap();
    assert!(blobs(&dir).is_empty());
    assert!(matches!(
        service.delete_attachment(second).await,
        Err(ServiceError::NotFound {
            entity: Entity::Attachment,
            ..
        })
    ));
}

#[tokio::test]
async fn uploading_a_file_again_mends_a_damaged_copy() {
    let (service, dir) = service().await;
    let target = item(&service).await;
    let first = attach(&service, target, "abc").await;
    fs::write(dir.path().join("attachments").join(ABC_SHA256), "a").unwrap();

    let second = attach(&service, target, "abc").await;

    for id in [first, second] {
        assert_eq!(service.read_attachment(id).await.unwrap(), b"abc");
    }
}

#[tokio::test]
async fn rejects_path_like_filenames_without_storing_anything() {
    let (service, dir) = service().await;
    let target = item(&service).await;

    for name in ["../escape", "a/b", "a\\b", "..", ".", "", "a\nb"] {
        let result = service
            .attach(target, name, "text/plain", b"abc".to_vec())
            .await;
        assert!(
            matches!(
                result,
                Err(ServiceError::Validation(ValidationError::InvalidFilename))
            ),
            "{name:?}"
        );
    }
    assert!(blobs(&dir).is_empty());
}

#[tokio::test]
async fn a_failed_attach_leaves_no_new_blob_and_keeps_shared_ones() {
    let (service, dir) = service().await;
    let target = item(&service).await;
    attach(&service, target, "abc").await;

    for content in ["abc", "other"] {
        let result = service
            .attach(
                AttachmentTarget::Item(ItemId(99)),
                "a",
                "text/plain",
                content.into(),
            )
            .await;
        assert!(matches!(result, Err(ServiceError::NotFound { .. })));
    }
    assert_eq!(blobs(&dir), [ABC_SHA256]);
}

#[tokio::test]
async fn a_rejected_insert_leaves_no_blob() {
    let dir = tempfile::tempdir().unwrap();
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    db::migrate(&pool).await.unwrap();
    sqlx::query(
        "CREATE TRIGGER refuse BEFORE INSERT ON attachments BEGIN SELECT RAISE(ABORT, 'no'); END",
    )
    .execute(&pool)
    .await
    .unwrap();
    let service = Service::open(pool, dir.path().join("attachments")).unwrap();
    let target = item(&service).await;

    let result = service
        .attach(target, "a", "text/plain", b"abc".to_vec())
        .await;

    assert!(matches!(result, Err(ServiceError::Database(_))));
    assert!(blobs(&dir).is_empty());
}

#[tokio::test]
async fn deleting_an_item_or_location_removes_only_its_attachments() {
    let (service, dir) = service().await;
    let first = item(&service).await;
    let second = item(&service).await;
    let place = service
        .create_location(&LocationDraft::new("bench"))
        .await
        .unwrap()
        .id;
    let AttachmentTarget::Item(first_item) = first else {
        unreachable!()
    };
    attach(&service, first, "abc").await;
    attach(&service, first, "only first").await;
    let kept = attach(&service, second, "abc").await;
    attach(&service, AttachmentTarget::Location(place), "on the bench").await;
    assert_eq!(blobs(&dir).len(), 3);

    service.delete_item(first_item).await.unwrap();
    assert_eq!(blobs(&dir).len(), 2);
    service
        .delete_location(place, DeleteMode::Unlink)
        .await
        .unwrap();

    assert_eq!(blobs(&dir), [ABC_SHA256]);
    assert_eq!(service.read_attachment(kept).await.unwrap(), b"abc");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn uploads_racing_deletes_never_lose_a_referenced_blob() {
    let (service, _dir) = service().await;
    let target = item(&service).await;

    for _ in 0..200 {
        let old = attach(&service, target, "abc").await;
        let (deleter, uploader) = (service.clone(), service.clone());
        let delete = tokio::spawn(async move { deleter.delete_attachment(old).await });
        let upload = tokio::spawn(async move { attach(&uploader, target, "abc").await });
        delete.await.unwrap().unwrap();
        let new = upload.await.unwrap();

        assert_eq!(service.read_attachment(new).await.unwrap(), b"abc");
        service.delete_attachment(new).await.unwrap();
    }
}

#[tokio::test]
async fn a_delete_the_caller_abandons_still_completes() {
    let (service, dir) = service().await;
    let target = item(&service).await;
    let id = attach(&service, target, "abc").await;

    poll_once_and_drop(service.delete_attachment(id)).await;

    tokio::time::timeout(Duration::from_secs(5), async {
        while !blobs(&dir).is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the abandoned delete should still remove the blob");
}

#[tokio::test]
async fn an_upload_the_caller_abandons_still_completes() {
    let (service, _dir) = service().await;
    let target = item(&service).await;

    let upload = service.attach(target, "a", "text/plain", b"abc".to_vec());
    poll_once_and_drop(upload).await;

    let stored = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(attachment) = service
                .list_attachments(target, PageRequest::default())
                .await
                .unwrap()
                .items
                .pop()
            {
                return attachment;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the abandoned upload should still be recorded");
    assert_eq!(service.read_attachment(stored.id).await.unwrap(), b"abc");
}

#[test]
fn a_read_overtaken_by_a_delete_reports_the_attachment_as_missing() {
    // One blocking thread, so occupying it holds the read between its row and its file.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path().join("attachments")).unwrap();
        let target = item(&service).await;
        let id = attach(&service, target, "abc").await;

        let (release, held) = std::sync::mpsc::channel::<()>();
        let holder = tokio::task::spawn_blocking(move || held.recv());
        let reader = service.clone();
        let read = tokio::spawn(async move { reader.read_attachment(id).await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        sqlx::query("DELETE FROM attachments")
            .execute(&pool)
            .await
            .unwrap();
        fs::remove_file(dir.path().join("attachments").join(ABC_SHA256)).unwrap();
        release.send(()).unwrap();
        holder.await.unwrap().unwrap();

        let result = read.await.unwrap();
        assert!(
            matches!(result, Err(ServiceError::NotFound { .. })),
            "{result:?}"
        );
    });
}

#[tokio::test]
async fn a_file_missing_under_a_live_attachment_is_a_storage_error() {
    let (service, dir) = service().await;
    let target = item(&service).await;
    let id = attach(&service, target, "abc").await;

    fs::remove_file(dir.path().join("attachments").join(ABC_SHA256)).unwrap();

    assert!(matches!(
        service.read_attachment(id).await,
        Err(ServiceError::Storage(_))
    ));
}

#[tokio::test]
async fn lists_only_the_attachments_of_an_existing_target() {
    let (service, _dir) = service().await;
    let on_item = item(&service).await;
    let place = service
        .create_location(&LocationDraft::new("bench"))
        .await
        .unwrap()
        .id;
    let on_place = AttachmentTarget::Location(place);
    assert_eq!(on_item.entity_id(), on_place.entity_id());

    for (target, content) in [(on_item, "item"), (on_place, "place")] {
        let id = attach(&service, target, content).await;
        let listed = service
            .list_attachments(target, PageRequest::default())
            .await
            .unwrap()
            .items;
        assert_eq!(listed.iter().map(|a| a.id).collect::<Vec<_>>(), [id]);
    }
    assert!(matches!(
        service
            .list_attachments(AttachmentTarget::Item(ItemId(99)), PageRequest::default())
            .await,
        Err(ServiceError::NotFound { .. })
    ));
}

#[tokio::test]
async fn one_service_at_a_time_holds_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    let attachments = dir.path().join("attachments");
    let first = Service::open(pool.clone(), &attachments).unwrap();
    let clone = first.clone();

    let second = Service::open(pool.clone(), &attachments);

    assert!(matches!(second, Err(ServiceError::DirectoryInUse(_))));
    drop(first);
    assert!(Service::open(pool.clone(), &attachments).is_err());
    drop(clone);
    Service::open(pool, &attachments).unwrap();
}

#[tokio::test]
async fn a_directory_that_cannot_be_opened_is_named_with_the_cause() {
    let dir = tempfile::tempdir().unwrap();
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    let in_the_way = dir.path().join("attachments");
    fs::write(&in_the_way, "a file").unwrap();

    let message = Service::open(pool, &in_the_way).unwrap_err().to_string();

    let cause = fs::create_dir(&in_the_way).unwrap_err().to_string();
    assert!(message.contains(in_the_way.to_str().unwrap()), "{message}");
    assert!(message.contains(&cause), "{message}");
}

#[cfg(unix)]
#[tokio::test]
async fn the_directory_and_its_lock_are_created_for_their_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let (_service, dir) = service().await;

    for (path, mode) in [("attachments", 0o700), ("attachments/.lock", 0o600)] {
        let made = fs::metadata(dir.path().join(path)).unwrap();
        assert_eq!(made.permissions().mode() & 0o777, mode, "{path}");
    }
}

async fn migrated_pool() -> sqlx::SqlitePool {
    let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
    db::migrate(&pool).await.unwrap();
    pool
}

async fn pending(pool: &sqlx::SqlitePool) -> Vec<String> {
    sqlx::query_scalar("SELECT sha256 FROM pending_blobs")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_failed_attach_keeps_a_file_this_database_did_not_write() {
    let dir = tempfile::tempdir().unwrap();
    let pool = migrated_pool().await;
    let service = Service::open(pool.clone(), dir.path().join("attachments")).unwrap();
    fs::write(dir.path().join("attachments").join(ABC_SHA256), "abc").unwrap();

    let nowhere = AttachmentTarget::Item(ItemId(99));
    let result = service
        .attach(nowhere, "a", "text/plain", b"abc".to_vec())
        .await;

    assert!(result.is_err());
    assert_eq!(blobs(&dir), [ABC_SHA256]);
    assert!(pending(&pool).await.is_empty());
}

#[tokio::test]
async fn a_file_that_cannot_be_unlinked_stays_pending() {
    let dir = tempfile::tempdir().unwrap();
    let pool = migrated_pool().await;
    let attachments = dir.path().join("attachments");
    let service = Service::open(pool.clone(), &attachments).unwrap();
    let target = item(&service).await;
    let id = attach(&service, target, "abc").await;
    assert!(pending(&pool).await.is_empty());
    // A directory where the file was cannot be unlinked as one, on any platform.
    let blob = attachments.join(ABC_SHA256);
    fs::remove_file(&blob).unwrap();
    fs::create_dir(&blob).unwrap();

    service.delete_attachment(id).await.unwrap();

    assert_eq!(pending(&pool).await, [ABC_SHA256]);
    fs::remove_dir(&blob).unwrap();
    fs::write(&blob, "abc").unwrap();
    service.sweep_attachments().await.unwrap();
    assert!(blobs(&dir).is_empty());
    assert!(pending(&pool).await.is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_that_cannot_be_looked_up_does_not_stop_the_sweep() {
    let (service, dir) = service().await;
    let target = item(&service).await;
    attach(&service, target, "abc").await;
    // A link to itself makes the lookup fail, where a missing file would only be absent.
    let blob = dir.path().join("attachments").join(ABC_SHA256);
    fs::remove_file(&blob).unwrap();
    std::os::unix::fs::symlink(&blob, &blob).unwrap();

    service.sweep_attachments().await.unwrap();
}

/// Puts a file of each name in the attachments directory.
fn plant(dir: &TempDir, names: &[&str]) {
    for name in names {
        fs::write(dir.path().join("attachments").join(name), "planted").unwrap();
    }
}

#[tokio::test]
async fn a_sweep_removes_temporary_files_and_leaves_every_other_file() {
    let (service, dir) = service().await;
    let unknown = "0".repeat(64);
    let digest_named_directory = "1".repeat(64);
    fs::create_dir(dir.path().join("attachments").join(&digest_named_directory)).unwrap();
    let kept = [
        ".tmpAb12Cd",
        ".upload-notes",
        "notes.tmp",
        "notes.txt",
        &unknown,
    ];
    plant(&dir, &kept);
    plant(&dir, &[".upload-Ab12Cd.tmp"]);

    service.sweep_attachments().await.unwrap();

    let mut kept: Vec<String> = kept.map(str::to_owned).to_vec();
    kept.push(digest_named_directory);
    kept.sort();
    assert_eq!(blobs(&dir), kept);
}

#[tokio::test]
async fn a_sweep_by_another_database_removes_none_of_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let attachments = dir.path().join("attachments");
    let first = Service::open(migrated_pool().await, &attachments).unwrap();
    let target = item(&first).await;
    attach(&first, target, "abc").await;
    attach(&first, target, "only in the first").await;
    let files = blobs(&dir);
    drop(first);

    let other = Service::open(migrated_pool().await, &attachments).unwrap();
    let target = item(&other).await;
    attach(&other, target, "only in the other").await;
    other.sweep_attachments().await.unwrap();

    let after = blobs(&dir);
    assert!(files.iter().all(|file| after.contains(file)), "{after:?}");
}

#[tokio::test]
async fn a_sweep_by_an_older_copy_of_the_database_removes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let attachments = dir.path().join("attachments");
    let url = |name: &str| format!("sqlite://{}", dir.path().join(name).display());
    let pool = db::connect_sqlite(&url("current.db")).await.unwrap();
    db::migrate(&pool).await.unwrap();
    let service = Service::open(pool.clone(), &attachments).unwrap();
    let target = item(&service).await;
    attach(&service, target, "before the copy").await;
    sqlx::query("VACUUM INTO ?")
        .bind(dir.path().join("older.db").to_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    attach(&service, target, "after the copy").await;
    let files = blobs(&dir);
    drop(service);

    let older = db::connect_sqlite(&url("older.db")).await.unwrap();
    let older = Service::open(older, &attachments).unwrap();
    older.sweep_attachments().await.unwrap();

    assert_eq!(blobs(&dir), files);
}
