mod common;

use std::fs;
use std::io::{Read, Write};

use common::archive::{database, inventory, read, sha256, temporary_files};
use common::{PASSWORD, add_person, define, service};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use prince_inventory_core::{
    AttachmentId, AttachmentTarget, CommentId, CommentTarget, EntityType, FieldType, ItemDraft,
    ItemId, ItemPatch, LocationDraft, LocationId, PageRequest, PersonId,
};
use prince_inventory_server::service::{Service, ServiceError, ServiceResult};
use serde_json::{Value, json};
use tar::EntryType;
use tempfile::TempDir;

const LIMIT: u64 = 64 * 1024 * 1024;

async fn restore_within(service: &Service, archive: &[u8], limit: u64) -> ServiceResult<()> {
    let mut incoming = service.receive_archive(limit)?;
    for part in archive.chunks(1000) {
        incoming.write(part).await?;
    }
    service.restore_archive(incoming).await
}

async fn restore(service: &Service, archive: &[u8]) -> ServiceResult<()> {
    restore_within(service, archive, LIMIT).await
}

async fn exported(service: &Service) -> Vec<u8> {
    read(service.export_archive().await.unwrap()).await
}

/// One entry of an archive a test makes.
#[derive(Clone)]
struct Entry {
    name: String,
    kind: EntryType,
    content: Vec<u8>,
}

impl Entry {
    fn file(name: &str, content: &[u8]) -> Self {
        Self {
            name: name.to_owned(),
            kind: EntryType::Regular,
            content: content.to_owned(),
        }
    }
}

fn unpacked(archive: &[u8]) -> Vec<Entry> {
    let mut archive = tar::Archive::new(GzDecoder::new(archive));
    let entries = archive.entries().unwrap();
    entries
        .map(|entry| {
            let mut entry = entry.unwrap();
            let name = entry.path().unwrap().to_str().unwrap().to_owned();
            let mut content = Vec::new();
            entry.read_to_end(&mut content).unwrap();
            Entry::file(&name, &content)
        })
        .collect()
}

fn tar_of(entries: &[Entry]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for entry in entries {
        let mut header = tar::Header::new_gnu();
        // Not `set_path`, which refuses the names a hostile archive has.
        let name = entry.name.as_bytes();
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.set_entry_type(entry.kind);
        header.set_size(entry.content.len() as u64);
        header.set_mode(0o600);
        header.set_cksum();
        tar.append(&header, entry.content.as_slice()).unwrap();
    }
    tar.into_inner().unwrap()
}

fn gzipped(content: &[u8]) -> Vec<u8> {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(content).unwrap();
    gzip.finish().unwrap()
}

fn packed(entries: &[Entry]) -> Vec<u8> {
    gzipped(&tar_of(entries))
}

/// The archive with `inventory.json` changed as text, since its order counts.
fn with_json(entries: &[Entry], from: &str, to: &str) -> Vec<Entry> {
    let mut entries = entries.to_vec();
    let json = String::from_utf8(entries[0].content.clone()).unwrap();
    assert!(json.contains(from), "{from} is not in {json}");
    entries[0].content = json.replacen(from, to, 1).into_bytes();
    entries
}

/// The archive as an older version of the format had it, which listed no people.
fn as_version(entries: &[Entry], version: u32) -> Vec<Entry> {
    let mut entries = entries.to_vec();
    let json = String::from_utf8(entries[0].content.clone()).unwrap();
    let (head, rest) = json.split_once(r#","people":["#).unwrap();
    let (_, rest) = rest.split_once(r#"],"fields":"#).unwrap();
    let head = head.replace(r#""version":6"#, &format!(r#""version":{version}"#));
    entries[0].content = format!(r#"{head},"fields":{rest}"#).into_bytes();
    entries
}

/// The files in the attachments directory, without its lock.
fn files(dir: &TempDir) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir.path().join("attachments"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != ".lock")
        .collect();
    names.sort_unstable();
    names
}

async fn pending(dir: &TempDir) -> Vec<String> {
    let pending = sqlx::query_scalar("SELECT sha256 FROM pending_blobs");
    pending.fetch_all(&database(dir).await).await.unwrap()
}

async fn assert_nothing_restored(service: &Service, dir: &TempDir) {
    let json = read(service.export_inventory().await.unwrap()).await;
    let document: Value = serde_json::from_slice(&json).unwrap();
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
    assert_eq!(files(dir), [""; 0]);
    assert_eq!(pending(dir).await, [""; 0]);
}

#[tokio::test]
async fn a_restored_inventory_is_the_exported_one() {
    let (original, _original_dir) = inventory().await;
    let change = serde_json::from_value(json!({"picture": "cordless-drill"})).unwrap();
    original.patch_item(ItemId(1), &change).await.unwrap();
    let archive = exported(&original).await;
    let (service, dir) = service().await;

    restore(&service, &archive).await.unwrap();

    let restored = service.get_item(ItemId(1)).await.unwrap();
    assert_eq!(
        restored.picture.map(String::from).as_deref(),
        Some("cordless-drill")
    );
    // Before the export, which clears the pending files when it ends.
    assert_eq!(pending(&dir).await, [""; 0]);
    assert_eq!(files(&dir), [sha256("manual")]);
    assert_eq!(exported(&service).await, archive);
    let file = service.read_attachment(AttachmentId(2)).await.unwrap();
    assert_eq!(file, b"manual");
    let search = service
        .search_items(
            "asa's a-1 gearbox",
            &Default::default(),
            PageRequest::default(),
        )
        .await
        .unwrap();
    assert_eq!(search.total, 1);
    assert_eq!(
        service.get_comment(CommentId(1)).await.unwrap().body,
        "Replaced gearbox"
    );
    assert_eq!(
        service.get_comment(CommentId(2)).await.unwrap().body,
        "Dry wall"
    );
    // The item with ID 2 and comment with ID 3 were deleted before the export.
    let next = service.create_item(&ItemDraft::new("next")).await.unwrap();
    assert_eq!(next.id.0, 3);
    let next_comment = service
        .create_comment(CommentTarget::Item(next.id), "Fresh")
        .await
        .unwrap();
    assert_eq!(next_comment.id.0, 4);
    let fresh_search = service
        .search_items("Fresh", &Default::default(), PageRequest::default())
        .await
        .unwrap();
    assert_eq!(fresh_search.total, 1);
}

/// The inventory with an image on its item, whose ID is returned.
async fn inventory_with_a_photo() -> (Service, TempDir, AttachmentId) {
    let (service, dir) = inventory().await;
    let target = AttachmentTarget::Item(ItemId(1));
    let photo = service.attach(target, "a.png", "image/png", "png".into());
    let photo = photo.await.unwrap().id;
    (service, dir, photo)
}

#[tokio::test]
async fn the_picture_order_and_the_drawing_are_restored() {
    let (original, _original_dir, photo) = inventory_with_a_photo().await;
    let target = AttachmentTarget::Item(ItemId(1));
    let later = original.attach(target, "b.png", "image/png", "later".into());
    let later = later.await.unwrap().id;
    let patch = serde_json::from_value(json!({
        "picture_attachment_ids": [later.0, photo.0], "picture": "cordless-drill",
    }))
    .unwrap();
    let item = original.patch_item(ItemId(1), &patch).await.unwrap();
    assert_eq!(item.image_ids, [later, photo]);
    let archive = exported(&original).await;
    let (service, _dir) = service().await;

    restore(&service, &archive).await.unwrap();
    restore(&service, &archive).await.unwrap();

    assert_eq!(service.get_item(ItemId(1)).await.unwrap(), item);
    assert_eq!(exported(&service).await, archive);
}

/// Version 5 records who wrote each comment, and no label codes.
#[tokio::test]
async fn a_version_5_archive_can_be_restored_twice() {
    let (original, _original_dir) = service().await;
    let saw = original.create_item(&ItemDraft::new("saw")).await.unwrap();
    let code = format!(r#""code":"{}","#, saw.code.unwrap().as_str());
    let entries = unpacked(&exported(&original).await);
    let entries = with_json(&entries, r#""version":6"#, r#""version":5"#);
    let old = packed(&with_json(&entries, &code, ""));
    let (restored, _dir) = service().await;

    restore(&restored, &old).await.unwrap();
    let first = restored.get_item(saw.id).await.unwrap().code;
    restore(&restored, &old).await.unwrap();

    assert!(first.is_some());
    assert_eq!(restored.get_item(saw.id).await.unwrap().code, first);
}

#[tokio::test]
async fn a_version_3_archive_keeps_the_drawing_of_an_item_with_a_photo() {
    let (original, _original_dir, photo) = inventory_with_a_photo().await;
    let drawn = serde_json::from_value(json!({"picture": "cordless-drill"})).unwrap();
    original.patch_item(ItemId(1), &drawn).await.unwrap();
    let entries = unpacked(&exported(&original).await);
    let old = packed(&as_version(&entries, 3));
    let (service, _dir) = service().await;

    restore(&service, &old).await.unwrap();
    restore(&service, &old).await.unwrap();

    let item = service.get_item(ItemId(1)).await.unwrap();
    assert_eq!(
        item.picture.map(String::from).as_deref(),
        Some("cordless-drill")
    );
    assert_eq!(item.primary_image_id, Some(photo));
}

#[tokio::test]
async fn a_position_on_what_is_no_image_of_an_item_refuses_the_archive() {
    let (original, _original_dir, photo) = inventory_with_a_photo().await;
    let patch = ItemPatch {
        picture_attachment_ids: Some(vec![photo]),
        ..ItemPatch::default()
    };
    original.patch_item(ItemId(1), &patch).await.unwrap();
    let entries = unpacked(&exported(&original).await);
    // The manual's media type, on the attachment that has a position.
    let archive = packed(&with_json(&entries, r#""image/png""#, r#""text/plain""#));
    let (service, _dir) = service().await;

    let refused = restore(&service, &archive).await.unwrap_err();

    assert!(
        matches!(refused, ServiceError::InvalidArchive(_)),
        "{refused}"
    );
}

#[tokio::test]
async fn an_archive_from_0_1_0_keeps_where_items_are() {
    let (service, _dir) = service().await;

    restore(&service, include_bytes!("archives/v0.1.0.tar.gz"))
        .await
        .unwrap();

    let item = service.get_item(ItemId(2)).await.unwrap();
    assert_eq!(item.parent_id, Some(LocationId(2)));
}

/// The archive is one that version 0.1.0 made. It stays as it is when the format changes.
#[tokio::test]
async fn a_backup_of_the_first_release_can_be_restored() {
    let (service, _dir) = service().await;

    restore(&service, include_bytes!("archives/v0.1.0.tar.gz"))
        .await
        .unwrap();

    let item = service.get_item(ItemId(2)).await.unwrap();
    assert_eq!(item.name, "Åsa's drill");
    assert_eq!(item.description, "Two batteries");
    assert_eq!(item.quantity.get(), 2);
    assert_eq!(
        serde_json::to_value(&item.extra).unwrap(),
        json!({
            "f_text": "GSR", "f_integer": 18, "f_float": 1.5, "f_boolean": true,
            "f_date": "2026-01-31", "f_url": "https://example.com/drill",
            "f_choice": ["red", "blue"], "f_size": "large",
        })
    );
    assert!(!item.archived);
    let old_saw = service.get_item(ItemId(3)).await.unwrap();
    assert!(old_saw.archived);
    let shelf = service.get_location(item.parent_id.unwrap()).await.unwrap();
    assert_eq!(shelf.name, "Shelf");
    let garage = service
        .get_location(shelf.parent_id.unwrap())
        .await
        .unwrap();
    assert_eq!(garage.name, "Garage");
    assert_eq!(
        serde_json::to_value(&garage.extra).unwrap(),
        json!({"floor": 0})
    );
    let tags = service.item_tags(item.id).await.unwrap();
    assert_eq!(
        tags.iter().map(|tag| &tag.name).collect::<Vec<_>>(),
        ["tools"]
    );
    let manuals = service
        .list_attachments(AttachmentTarget::Item(item.id), PageRequest::default())
        .await
        .unwrap();
    let file = service.read_attachment(manuals.items[0].id).await.unwrap();
    assert_eq!(file, b"manual");
    let shelf = AttachmentTarget::Location(shelf.id);
    let plans = service
        .list_attachments(shelf, PageRequest::default())
        .await
        .unwrap();
    assert_eq!(plans.items[0].filename.as_str(), "plan.txt");
    let plan = service.read_attachment(plans.items[0].id).await.unwrap();
    assert_eq!(plan, b"plan");
    // The item with ID 4 was deleted before the export.
    let next = service.create_item(&ItemDraft::new("next")).await.unwrap();
    assert_eq!(next.id, ItemId(5));
}

#[tokio::test]
async fn an_archive_with_images_and_v010_can_both_be_restored_twice() {
    // 1. v0.1.0 archive restored twice stays idempotent even though it lacks `primary_image_id`.
    let (v010, _v010_dir) = service().await;
    let legacy = include_bytes!("archives/v0.1.0.tar.gz");
    restore(&v010, legacy).await.unwrap();
    restore(&v010, legacy).await.unwrap();

    // 2. Inventory with image attachments on an item and location restores primary_image_id and
    // stays idempotent on double-restore.
    let (original, _orig_dir) = inventory().await;
    let item_img = original
        .attach(
            AttachmentTarget::Item(ItemId(1)),
            "drill.png",
            "image/png",
            b"png-bytes".to_vec(),
        )
        .await
        .unwrap();
    let loc_img = original
        .attach(
            AttachmentTarget::Location(LocationId(1)),
            "shelf.jpg",
            "image/jpeg",
            b"jpg-bytes".to_vec(),
        )
        .await
        .unwrap();
    assert_eq!(
        original.get_item(ItemId(1)).await.unwrap().primary_image_id,
        Some(item_img.id)
    );
    assert_eq!(
        original
            .get_location(LocationId(1))
            .await
            .unwrap()
            .primary_image_id,
        Some(loc_img.id)
    );
    let archive = exported(&original).await;

    let (restored, _restored_dir) = service().await;
    restore(&restored, &archive).await.unwrap();
    assert_eq!(
        restored.get_item(ItemId(1)).await.unwrap().primary_image_id,
        Some(item_img.id)
    );
    assert_eq!(
        restored
            .get_location(LocationId(1))
            .await
            .unwrap()
            .primary_image_id,
        Some(loc_img.id)
    );
    restore(&restored, &archive).await.unwrap();
    assert_eq!(exported(&restored).await, archive);
}

#[tokio::test]
async fn a_primary_image_id_in_an_archive_is_ignored() {
    let (service, _dir) = inventory().await;
    let archive = exported(&service).await;
    let (from, to) = (r#""primary_image_id":null"#, r#""primary_image_id":7"#);
    let mut entries = unpacked(&archive);
    let mut replaced = 0usize;
    while String::from_utf8_lossy(&entries[0].content).contains(from) {
        entries = with_json(&entries, from, to);
        replaced += 1;
    }
    assert!(
        replaced >= 2,
        "expected location and item entries to contain primary_image_id"
    );

    restore(&service, &packed(&entries)).await.unwrap();

    assert_eq!(exported(&service).await, archive);
}

#[tokio::test]
async fn an_empty_archive_keeps_the_last_ids_from_being_given_out() {
    let (original, _original_dir) = service().await;
    let gone = original.create_item(&ItemDraft::new("gone")).await.unwrap();
    original.delete_item(gone.id).await.unwrap();
    let archive = exported(&original).await;
    let (service, dir) = service().await;

    restore(&service, &archive).await.unwrap();

    assert_nothing_restored(&service, &dir).await;
    let next = service.create_item(&ItemDraft::new("next")).await.unwrap();
    assert_eq!(next.id.0, 2);
}

#[tokio::test]
async fn an_inventory_that_gave_out_higher_ids_goes_on_from_them() {
    let (original, _original_dir) = inventory().await;
    let archive = exported(&original).await;
    let (service, _dir) = service().await;
    for name in ["one", "two", "three", "four"] {
        let item = service.create_item(&ItemDraft::new(name)).await.unwrap();
        service.delete_item(item.id).await.unwrap();
    }

    restore(&service, &archive).await.unwrap();

    let next = service.create_item(&ItemDraft::new("next")).await.unwrap();
    assert_eq!(next.id.0, 5);
}

#[tokio::test]
async fn the_same_archive_again_changes_nothing() {
    let (service, dir) = inventory().await;
    let archive = exported(&service).await;
    let gone = service.create_item(&ItemDraft::new("gone")).await.unwrap();
    service.delete_item(gone.id).await.unwrap();
    let before = exported(&service).await;

    restore(&service, &archive).await.unwrap();

    assert_eq!(exported(&service).await, before);
    assert_eq!(temporary_files(&dir), 0);
}

#[tokio::test]
async fn the_same_archive_again_puts_lost_and_damaged_files_back() {
    let (service, dir) = inventory().await;
    let target = AttachmentTarget::Item(ItemId(1));
    let attached = service.attach(target, "b.txt", "text/plain", "warranty".into());
    attached.await.unwrap();
    let archive = exported(&service).await;
    let attachments = dir.path().join("attachments");
    fs::remove_file(attachments.join(sha256("manual"))).unwrap();
    fs::write(attachments.join(sha256("warranty")), "damage").unwrap();

    restore(&service, &archive).await.unwrap();

    assert_eq!(pending(&dir).await, [""; 0]);
    assert_eq!(exported(&service).await, archive);
}

#[tokio::test]
async fn an_inventory_with_other_records_is_refused() {
    let (original, _original_dir) = inventory().await;
    let archive = exported(&original).await;
    let changed = {
        let (service, dir) = inventory().await;
        let rename = ItemPatch {
            name: Some("saw".to_owned()),
            ..ItemPatch::default()
        };
        service.patch_item(ItemId(1), &rename).await.unwrap();
        (service, dir)
    };
    let with_field = service().await;
    define(&with_field.0, EntityType::Item, "size", FieldType::Text).await;
    let with_tag = service().await;
    with_tag.0.create_tag("wood").await.unwrap();
    let with_location = service().await;
    let location = LocationDraft::new("Shelf");
    with_location.0.create_location(&location).await.unwrap();
    let with_comment = inventory().await;
    with_comment
        .0
        .create_comment(CommentTarget::Item(ItemId(1)), "later")
        .await
        .unwrap();

    for (service, dir) in [changed, with_field, with_tag, with_location, with_comment] {
        let before = exported(&service).await;

        let refused = restore(&service, &archive).await.unwrap_err();

        assert!(matches!(refused, ServiceError::InventoryNotEmpty));
        assert_eq!(exported(&service).await, before);
        assert_eq!(temporary_files(&dir), 0);
    }
}

#[tokio::test]
async fn the_same_records_with_higher_last_ids_are_refused() {
    let (service, _dir) = inventory().await;
    let entries = unpacked(&exported(&service).await);
    for (from, to) in [
        (r#""last_ids":{"item":2"#, r#""last_ids":{"item":3"#),
        (r#""comment":3"#, r#""comment":4"#),
    ] {
        let higher = with_json(&entries, from, to);

        let refused = restore(&service, &packed(&higher)).await.unwrap_err();

        assert!(matches!(refused, ServiceError::InventoryNotEmpty));
    }
}

#[tokio::test]
async fn an_archive_that_is_not_as_exported_is_refused_whole() {
    let (original, _original_dir) = inventory().await;
    let archive = exported(&original).await;
    let good = unpacked(&archive);
    let name = format!("attachments/{}", sha256("manual"));
    let with = |change: &dyn Fn(&mut Vec<Entry>)| {
        let mut entries = good.clone();
        change(&mut entries);
        packed(&entries)
    };
    let renamed = |name: &str| with(&|entries| entries[1].name = name.to_owned());
    let of_kind = |kind| with(&|entries| entries[1].kind = kind);
    let json = |from: &str, to: &str| packed(&with_json(&good, from, to));
    let mut bad_checksum = archive.clone();
    let checksum = bad_checksum.len() - 8;
    bad_checksum[checksum] ^= 1;
    let mut cut_off = tar_of(&good);
    // Within the content of the last file, 6 bytes before the padding and the two empty blocks.
    cut_off.truncate(cut_off.iter().rposition(|byte| *byte != 0).unwrap());

    let mut large_json = tar::Header::new_gnu();
    large_json.set_path("inventory.json").unwrap();
    large_json.set_entry_type(EntryType::Regular);
    large_json.set_size(256 * 1024 * 1024 + 1);
    large_json.set_cksum();

    for (archive, reason) in [
        (Vec::new(), "it cannot be read"),
        (gzipped(large_json.as_bytes()), "more than 268435456 bytes"),
        (b"no archive".to_vec(), "it cannot be read"),
        (gzipped(b""), "it is empty"),
        (gzipped(&[1; 2048]), "it cannot be read"),
        (archive[..archive.len() / 2].to_vec(), "it cannot be read"),
        (bad_checksum, "it cannot be read"),
        (gzipped(&cut_off), "it ends too early"),
        (with(&|entries| entries.reverse()), "is not first"),
        (with(&|entries| drop(entries.pop())), "it is missing"),
        (
            with(&|entries| entries.push(entries[1].clone())),
            "it is there twice",
        ),
        (
            with(&|entries| entries.push(entries[0].clone())),
            "it is there twice",
        ),
        (
            with(&|entries| {
                let extra = Entry::file(&format!("attachments/{}", sha256("x")), b"x");
                entries.push(extra);
            }),
            "no attachment names it",
        ),
        (renamed("../escaped"), "no attachment names it"),
        (renamed("/tmp/escaped"), "no attachment names it"),
        (renamed(&format!("./{name}")), "no attachment names it"),
        (
            with(&|entries| entries[1].content = b"manuaL".to_vec()),
            "does not match its digest",
        ),
        (
            with(&|entries| entries[1].content = b"manua".to_vec()),
            "it has 5 bytes, not 6",
        ),
        (of_kind(EntryType::Symlink), "not a plain file"),
        (of_kind(EntryType::Link), "not a plain file"),
        (of_kind(EntryType::Directory), "not a plain file"),
        (of_kind(EntryType::XHeader), "not a plain file"),
        (of_kind(EntryType::XGlobalHeader), "not a plain file"),
        (of_kind(EntryType::GNULongName), "not a plain file"),
        (of_kind(EntryType::GNULongLink), "not a plain file"),
        (of_kind(EntryType::GNUSparse), "not a plain file"),
        (json(r#""version":6"#, r#""version":7"#), "version is 7"),
        (json(r#""name":"drill""#, r#""name":"""#), "empty"),
        (
            json(r#""parent_id":null"#, r#""parent_id":1"#),
            "inside itself",
        ),
        (
            json(r#""size_bytes":6"#, r#""size_bytes":7"#),
            "another size",
        ),
        (
            json(
                r#""last_ids":{"item":2"#,
                r#""last_ids":{"item":4503599627370497"#,
            ),
            "last item ID",
        ),
    ] {
        let (service, dir) = service().await;

        let refused = restore(&service, &archive).await.expect_err(reason);

        let ServiceError::InvalidArchive(error) = refused else {
            panic!("{reason}: {refused}");
        };
        assert!(error.to_string().contains(reason), "{reason}: {error}");
        assert_nothing_restored(&service, &dir).await;
        assert!(!dir.path().join("escaped").exists());
    }
}

#[tokio::test]
async fn an_archive_is_limited_as_sent_and_as_unpacked() {
    let (original, _original_dir) = inventory().await;
    let archive = exported(&original).await;
    let tar = tar_of(&unpacked(&archive));
    // After the last entry, where only the checksum of the whole is still wanted.
    let padded = gzipped(&[tar.as_slice(), &vec![0; 1024 * 1024]].concat());
    let (service, dir) = service().await;

    for (archive, limit) in [
        (&archive, archive.len() as u64 - 1),
        (&archive, tar.len() as u64 - 1024),
        (&padded, 1024 * 1024),
    ] {
        let refused = restore_within(&service, archive, limit).await;

        let refused = refused.unwrap_err();
        assert!(matches!(refused, ServiceError::ArchiveTooLarge(at) if at == limit));
        assert_nothing_restored(&service, &dir).await;
    }
    let mut incoming = service.receive_archive(3).unwrap();
    incoming.write(b"abc").await.unwrap();
    let refused = incoming.write(b"d").await.unwrap_err();
    assert!(matches!(refused, ServiceError::ArchiveTooLarge(3)));
    let limit = padded.len().max(tar.len() + 1024 * 1024) as u64;
    restore_within(&service, &padded, limit).await.unwrap();
}

#[tokio::test]
async fn a_damaged_file_that_is_there_already_is_replaced() {
    let (original, _original_dir) = inventory().await;
    let archive = exported(&original).await;
    let (service, dir) = service().await;
    let file = dir.path().join("attachments").join(sha256("manual"));
    fs::write(&file, "damage").unwrap();

    restore(&service, &archive).await.unwrap();

    assert_eq!(fs::read(&file).unwrap(), b"manual");
}

#[tokio::test]
async fn a_failure_while_storing_leaves_no_record_and_only_the_files_that_were_there() {
    let (original, _original_dir) = inventory().await;
    let target = AttachmentTarget::Item(ItemId(1));
    let attached = original.attach(target, "b.txt", "text/plain", "warranty".into());
    attached.await.unwrap();
    let archive = exported(&original).await;
    let (service, dir) = service().await;
    let of_another = dir.path().join("attachments").join(sha256("manual"));
    fs::write(&of_another, "manual").unwrap();
    let pool = database(&dir).await;
    sqlx::raw_sql(
        "CREATE TRIGGER fail BEFORE INSERT ON attachments WHEN new.id = 3 \
         BEGIN SELECT RAISE(ABORT, 'full'); END",
    )
    .execute(&pool)
    .await
    .unwrap();

    let failed = restore(&service, &archive).await.unwrap_err();

    assert!(matches!(failed, ServiceError::Database(_)), "{failed}");
    assert_eq!(files(&dir), [sha256("manual")]);
    fs::remove_file(&of_another).unwrap();
    assert_nothing_restored(&service, &dir).await;
}

async fn execute(dir: &TempDir, sql: &'static str) {
    sqlx::query(sql)
        .execute(&database(dir).await)
        .await
        .unwrap();
}

async fn comment_by(service: &Service, author: PersonId, body: &str) -> CommentId {
    let target = CommentTarget::Item(ItemId(1));
    let comment = service.create_comment_by(Some(author), target, body);
    comment.await.unwrap().id
}

/// The author's ID, name and whether they are removed.
async fn author(service: &Service, comment: CommentId) -> (i64, String, bool) {
    let author = service.get_comment(comment).await.unwrap().author.unwrap();
    (author.id.0, author.name, author.removed)
}

/// An archive with a comment by `ann`, one by `Bo` and one by `Cy`, who is removed. `Dee` wrote
/// nothing.
async fn household() -> (Vec<u8>, [CommentId; 3]) {
    let (original, dir) = service().await;
    original.create_item(&ItemDraft::new("saw")).await.unwrap();
    original.set_first_person("ann", PASSWORD).await.unwrap();
    let bo = add_person(dir.path(), "Bo").await;
    let cy = add_person(dir.path(), "Cy").await;
    add_person(dir.path(), "Dee").await;
    let comments = [
        comment_by(&original, PersonId(1), "Sharpened").await,
        comment_by(&original, bo, "Oiled").await,
        comment_by(&original, cy, "Lent out").await,
    ];
    execute(
        &dir,
        "UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z' WHERE name = 'Cy'",
    )
    .await;
    (exported(&original).await, comments)
}

/// A server set up by `Ann`, with another person the archive of [`household`] lacks.
async fn home_of_ann() -> (Service, TempDir) {
    let (service, dir) = service().await;
    service.set_first_person("Ann", PASSWORD).await.unwrap();
    add_person(dir.path(), "Eve").await;
    (service, dir)
}

#[tokio::test]
async fn a_restore_matches_people_by_name_and_adds_the_others_without_a_way_to_sign_in() {
    let (archive, [by_ann, by_bo, by_cy]) = household().await;
    let (service, dir) = home_of_ann().await;

    restore(&service, &archive).await.unwrap();

    assert_eq!(author(&service, by_ann).await, (1, "Ann".to_owned(), false));
    let (_, name, removed) = author(&service, by_bo).await;
    assert_eq!((name.as_str(), removed), ("Bo", false));
    let (_, name, removed) = author(&service, by_cy).await;
    assert_eq!((name.as_str(), removed), ("Cy", true));
    let names: Vec<(String, bool)> =
        sqlx::query_as("SELECT name, password_hash IS NULL FROM users ORDER BY name_key")
            .fetch_all(&database(&dir).await)
            .await
            .unwrap();
    let names: Vec<_> = names
        .iter()
        .map(|(name, none)| (name.as_str(), *none))
        .collect();
    assert_eq!(
        names,
        [
            ("Ann", false),
            ("Bo", true),
            ("Cy", true),
            ("Dee", true),
            ("Eve", false)
        ]
    );
}

#[tokio::test]
async fn the_same_archive_again_looks_only_at_who_wrote_each_comment() {
    let (archive, _) = household().await;
    let (service, dir) = home_of_ann().await;
    restore(&service, &archive).await.unwrap();

    restore(&service, &archive).await.unwrap();
    for change in [
        "UPDATE users SET removed_at = '2030-01-01T00:00:00.000Z' WHERE name = 'Ann'",
        "UPDATE users SET name = 'Dan', name_key = 'dan' WHERE name = 'Dee'",
        "UPDATE users SET name = 'BO' WHERE name = 'Bo'",
    ] {
        execute(&dir, change).await;
        restore(&service, &archive).await.expect(change);
    }
    execute(
        &dir,
        "UPDATE users SET name = 'Bob', name_key = 'bob' WHERE name = 'BO'",
    )
    .await;
    let before = exported(&service).await;

    let refused = restore(&service, &archive).await.unwrap_err();

    assert!(
        matches!(refused, ServiceError::InventoryNotEmpty),
        "{refused}"
    );
    assert_eq!(exported(&service).await, before);
}

#[tokio::test]
async fn the_limit_on_people_does_not_stop_a_restore() {
    let (original, original_dir) = service().await;
    original.set_first_person("Ann", PASSWORD).await.unwrap();
    for number in 1..25 {
        add_person(original_dir.path(), &format!("Person {number}")).await;
    }
    let (service, dir) = service().await;

    restore(&service, &exported(&original).await).await.unwrap();

    let people: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&database(&dir).await)
        .await
        .unwrap();
    assert_eq!(people, 25);
}

#[tokio::test]
async fn a_restore_that_would_list_more_people_than_an_archive_can_changes_nothing() {
    let (archive, _) = household().await;
    let (service, dir) = home_of_ann().await;
    execute(
        &dir,
        "WITH RECURSIVE n(i) AS (SELECT 3 UNION ALL SELECT i + 1 FROM n WHERE i < 10000) \
         INSERT INTO users (name, name_key) SELECT 'Filler ' || i, 'filler ' || i FROM n",
    )
    .await;
    let before = exported(&service).await;

    let refused = restore(&service, &archive).await.unwrap_err();

    assert_eq!(
        refused.to_string(),
        "person 'Bo': an archive can list at most 10000 people"
    );
    assert_eq!(exported(&service).await, before);

    // Room for Bo, Cy and Dee. Ann is matched and takes none.
    execute(
        &dir,
        "DELETE FROM users WHERE name IN ('Filler 3', 'Filler 4', 'Filler 5')",
    )
    .await;
    restore(&service, &archive).await.unwrap();
    exported(&service).await;
}

#[tokio::test]
async fn people_restored_before_first_run_setup_leave_it_open() {
    let (archive, _) = household().await;
    let (service, _dir) = service().await;

    restore(&service, &archive).await.unwrap();

    assert!(service.set_first_person("Eve", PASSWORD).await.unwrap());
}

#[tokio::test]
async fn comments_of_a_version_4_archive_have_no_author() {
    let (archive, comments) = household().await;
    let old = packed(&as_version(&unpacked(&archive), 4));
    let (service, _dir) = home_of_ann().await;

    restore(&service, &old).await.unwrap();
    restore(&service, &old).await.unwrap();

    for comment in comments {
        assert_eq!(service.get_comment(comment).await.unwrap().author, None);
    }
}

#[tokio::test]
async fn an_archive_from_before_authors_is_the_same_whoever_wrote_the_comments() {
    let (service, dir) = inventory().await;
    let unsigned = exported(&service).await;
    let old = packed(&as_version(&unpacked(&unsigned), 4));
    // As an upgrade does, which gives the comments to the first person.
    service.set_first_person("Ann", PASSWORD).await.unwrap();
    execute(&dir, "UPDATE comments SET author_id = 1").await;
    let before = exported(&service).await;

    restore(&service, &old).await.unwrap();
    let refused = restore(&service, &unsigned).await.unwrap_err();

    assert!(
        matches!(refused, ServiceError::InventoryNotEmpty),
        "{refused}"
    );
    assert_eq!(exported(&service).await, before);
}
