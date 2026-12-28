//! An inventory with something of everything, and what a test of its archive looks at.
#![allow(dead_code)]

use std::fs;

use prince_inventory_core::{
    AttachmentTarget, CommentTarget, EntityType, FieldType, ItemDraft, LocationDraft, LocationPatch,
};
use prince_inventory_server::db;
use prince_inventory_server::service::{Export, Service};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tempfile::TempDir;
use tokio::io::AsyncReadExt;

use super::{define, service};

/// A second way into the database, for what the service would not write.
pub async fn database(dir: &TempDir) -> SqlitePool {
    let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
    db::connect_sqlite(&url).await.unwrap()
}

pub fn temporary_files(dir: &TempDir) -> usize {
    fs::read_dir(dir.path().join("attachments"))
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            let name = name.to_string_lossy();
            // What the sweep at startup removes.
            name.starts_with(".upload-") && name.ends_with(".tmp")
        })
        .count()
}

/// Two fields, a location inside a later one, two tags, an item before a deleted one, the same
/// file on the item and a location, and a comment on each before a deleted one.
pub async fn inventory() -> (Service, TempDir) {
    let (service, dir) = service().await;
    define(&service, EntityType::Item, "serial", FieldType::Text).await;
    define(&service, EntityType::Location, "serial", FieldType::Integer).await;
    let shelf = service
        .create_location(&LocationDraft::new("Shelf"))
        .await
        .unwrap();
    let garage = service
        .create_location(&LocationDraft::new("Garage"))
        .await
        .unwrap();
    let inside = LocationPatch {
        parent_id: Some(Some(garage.id)),
        extra: Some([("serial".to_owned(), json!(7))].into_iter().collect()),
        ..LocationPatch::default()
    };
    service.patch_location(shelf.id, &inside).await.unwrap();
    let mut drill = ItemDraft::new("drill");
    drill.location_id = Some(shelf.id);
    drill.extra.insert("serial".to_owned(), json!("A-1"));
    let drill = service.create_item(&drill).await.unwrap();
    let gone = service.create_item(&ItemDraft::new("gone")).await.unwrap();
    service.delete_item(gone.id).await.unwrap();
    for name in ["power", "Åsa's"] {
        let tag = service.create_tag(name).await.unwrap();
        service.add_item_tag(drill.id, tag.id).await.unwrap();
    }
    for (target, content) in [
        (AttachmentTarget::Item(drill.id), "manual"),
        (AttachmentTarget::Location(garage.id), "manual"),
    ] {
        service
            .attach(target, "a.txt", "text/plain", content.into())
            .await
            .unwrap();
    }
    service
        .create_comment(CommentTarget::Item(drill.id), "Replaced gearbox")
        .await
        .unwrap();
    service
        .create_comment(CommentTarget::Location(garage.id), "Dry wall")
        .await
        .unwrap();
    let gone_comment = service
        .create_comment(CommentTarget::Item(drill.id), "stale")
        .await
        .unwrap();
    service.delete_comment(gone_comment.id).await.unwrap();
    (service, dir)
}

pub async fn read(mut export: Export) -> Vec<u8> {
    let mut content = Vec::new();
    export.read_to_end(&mut content).await.unwrap();
    assert_eq!(content.len() as u64, export.size_bytes());
    content
}

pub fn sha256(content: &str) -> String {
    Sha256::digest(content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
