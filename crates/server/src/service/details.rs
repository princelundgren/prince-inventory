//! One record with what it takes to say where it is and what belongs to it.

use prince_inventory_core::{
    AttachmentTarget, Item, ItemId, Location, LocationId, MAX_LOCATION_DEPTH, Tag,
};
use serde::Serialize;
use sqlx::sqlite::SqliteConnection;

use super::items::fetch_item;
use super::locations::fetch_location;
use super::tags::fetch_item_tags;
use super::{Service, ServiceResult};

/// An item, the names of its location and the ones around that, top level first, its tags and the
/// names of its files.
#[derive(Debug, Serialize)]
pub(crate) struct ItemDetails {
    #[serde(flatten)]
    item: Item,
    location_path: Vec<String>,
    tags: Vec<Tag>,
    files: Vec<String>,
}

/// A location, the names from the top level down to its own, and the names of its files.
#[derive(Debug, Serialize)]
pub(crate) struct LocationDetails {
    #[serde(flatten)]
    location: Location,
    path: Vec<String>,
    files: Vec<String>,
}

impl Service {
    pub(crate) async fn item_details(&self, id: ItemId) -> ServiceResult<ItemDetails> {
        // One snapshot for every read, so the parts agree.
        let mut tx = self.pool.begin().await?;
        let item = fetch_item(&mut tx, id).await?;
        let location_path = match item.location_id {
            Some(location) => path_of(&mut tx, location).await?,
            None => Vec::new(),
        };
        let tags = fetch_item_tags(&mut tx, id).await?;
        let files = file_names(&mut tx, AttachmentTarget::Item(id)).await?;
        Ok(ItemDetails {
            item,
            location_path,
            tags,
            files,
        })
    }

    pub(crate) async fn location_details(&self, id: LocationId) -> ServiceResult<LocationDetails> {
        // One snapshot for every read, so the parts agree.
        let mut tx = self.pool.begin().await?;
        let location = fetch_location(&mut tx, id).await?;
        let path = path_of(&mut tx, id).await?;
        let files = file_names(&mut tx, AttachmentTarget::Location(id)).await?;
        Ok(LocationDetails {
            location,
            path,
            files,
        })
    }
}

/// The names from the top-level location down to this one. The bound ends a cycle, which only a
/// damaged database has.
async fn path_of(conn: &mut SqliteConnection, id: LocationId) -> ServiceResult<Vec<String>> {
    let names = sqlx::query_scalar(
        "WITH RECURSIVE path (name, parent_id, height) AS ( \
             SELECT name, parent_id, 0 FROM locations WHERE id = ?1 \
             UNION ALL \
             SELECT l.name, l.parent_id, p.height + 1 FROM locations l \
             JOIN path p ON l.id = p.parent_id \
             WHERE p.height + 1 < ?2 \
         ) SELECT name FROM path ORDER BY height DESC",
    )
    .bind(id.0)
    .bind(MAX_LOCATION_DEPTH as i64)
    .fetch_all(conn)
    .await?;
    Ok(names)
}

async fn file_names(
    conn: &mut SqliteConnection,
    target: AttachmentTarget,
) -> ServiceResult<Vec<String>> {
    let names = sqlx::query_scalar(
        "SELECT filename FROM attachments WHERE entity_type = ? AND entity_id = ? ORDER BY id",
    )
    .bind(target.entity_type().as_str())
    .bind(target.entity_id())
    .fetch_all(conn)
    .await?;
    Ok(names)
}
