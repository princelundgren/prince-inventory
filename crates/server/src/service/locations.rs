use std::collections::HashMap;

use prince_inventory_core::{
    AttachmentId, AttachmentTarget, CommentTarget, DeleteMode, EntityType, Location, LocationDraft,
    LocationId, LocationNode, LocationPatch, MAX_LOCATION_DEPTH, Page, PageRequest,
    ValidationError, check_extra_size, validate_description, validate_name,
};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::types::Json;

use super::attachments::{delete_attachment_rows, run_to_completion};
use super::comments::delete_comment_rows;
use super::fields::{check_record_extra_patch, extra_for_new_record};
use super::{Entity, Service, ServiceError, ServiceResult, require};

macro_rules! select_locations {
    ($tail:literal) => {
        concat!(
            "SELECT id, name, parent_id, description, extra, ",
            "(SELECT a.id ",
            crate::service::attachments::inline_images_sql!("location", "locations.id"),
            "ORDER BY a.id LIMIT 1) AS primary_image_id",
            ", created_at, updated_at ",
            "FROM locations ",
            $tail
        )
    };
}

impl Service {
    /// Fields with a default that `extra` leaves out are stored with it. Every key of `extra`
    /// must be a location field and its value must fit.
    pub async fn create_location(&self, draft: &LocationDraft) -> ServiceResult<Location> {
        let name = validate_name(&draft.name)?;
        validate_description(&draft.description)?;
        let mut tx = self.begin_write().await?;
        // The foreign key alone would accept a row naming its own not-yet-assigned id.
        if let Some(parent) = draft.parent_id {
            require(&mut tx, Entity::Location, parent.0).await?;
        }
        let extra = extra_for_new_record(&mut tx, EntityType::Location, &draft.extra).await?;
        let id = sqlx::query(
            "INSERT INTO locations (name, parent_id, description, extra) VALUES (?, ?, ?, ?)",
        )
        .bind(name)
        .bind(draft.parent_id.map(|id| id.0))
        .bind(&draft.description)
        .bind(Json(&extra))
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        if draft.parent_id.is_some() {
            refuse_too_deep(&mut tx).await?;
        }
        let location = fetch_location(&mut tx, LocationId(id)).await?;
        tx.commit().await?;
        Ok(location)
    }

    pub async fn get_location(&self, id: LocationId) -> ServiceResult<Location> {
        fetch_location(&mut *self.pool.acquire().await?, id).await
    }

    /// Locations, oldest first.
    pub async fn list_locations(&self, page: PageRequest) -> ServiceResult<Page<Location>> {
        // One snapshot for both reads, so the total agrees with the rows.
        let mut tx = self.pool.begin().await?;
        let total = sqlx::query_scalar("SELECT COUNT(*) FROM locations")
            .fetch_one(&mut *tx)
            .await?;
        let rows = sqlx::query(select_locations!("ORDER BY id LIMIT ? OFFSET ?"))
            .bind(page.limit())
            .bind(page.offset())
            .fetch_all(&mut *tx)
            .await?;
        let locations = rows
            .iter()
            .map(location_from_row)
            .collect::<Result<_, _>>()?;
        Ok(page.answer(locations, total))
    }

    /// The top-level locations, each with the locations in it, ordered by name, ignoring case.
    pub async fn location_tree(&self) -> ServiceResult<Vec<LocationNode>> {
        let rows = sqlx::query("SELECT id, parent_id, name FROM locations")
            .fetch_all(&self.pool)
            .await?;
        let mut children: HashMap<Option<i64>, Vec<(i64, String)>> = HashMap::new();
        for row in rows {
            let child = (row.try_get("id")?, row.try_get("name")?);
            let parent = row.try_get("parent_id")?;
            children.entry(parent).or_default().push(child);
        }
        // Not in SQL, since SQLite's NOCASE folds ASCII only.
        for siblings in children.values_mut() {
            siblings.sort_by_cached_key(|(id, name)| (name.to_lowercase(), *id));
        }
        Ok(nodes_under(None, &mut children))
    }

    /// Changes what the patch names and leaves the rest; a parent inside the location itself is
    /// refused. Only what a patch of `extra` names is checked, and no default is filled in. An
    /// empty patch changes nothing, the timestamp included.
    pub async fn patch_location(
        &self,
        id: LocationId,
        patch: &LocationPatch,
    ) -> ServiceResult<Location> {
        if patch.is_empty() {
            return self.get_location(id).await;
        }
        let mut tx = self.begin_write().await?;
        let draft = patch.apply(&fetch_location(&mut tx, id).await?);
        let name = validate_name(&draft.name)?;
        validate_description(&draft.description)?;
        if let Some(Some(parent)) = patch.parent_id {
            require(&mut tx, Entity::Location, parent.0).await?;
            refuse_cycle(&mut tx, id, parent).await?;
        }
        if let Some(extra) = &patch.extra
            && !extra.is_empty()
        {
            check_record_extra_patch(&mut tx, EntityType::Location, extra).await?;
            // Only a patch of `extra`, so a record already over the limit can still be edited.
            check_extra_size(&draft.extra)?;
        }
        sqlx::query(
            "UPDATE locations SET name = ?, parent_id = ?, description = ?, extra = ?, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?",
        )
        .bind(name)
        .bind(draft.parent_id.map(|id| id.0))
        .bind(&draft.description)
        .bind(Json(&draft.extra))
        .bind(id.0)
        .execute(&mut *tx)
        .await?;
        if matches!(patch.parent_id, Some(Some(_))) {
            refuse_too_deep(&mut tx).await?;
        }
        let location = fetch_location(&mut tx, id).await?;
        tx.commit().await?;
        Ok(location)
    }

    /// Deletes one location with its attachments and comments; `mode` says what happens to its
    /// contents. Items are never deleted.
    pub async fn delete_location(&self, id: LocationId, mode: DeleteMode) -> ServiceResult<()> {
        let service = self.clone();
        run_to_completion(async move {
            let _guard = service.blobs.lock().await;
            let mut tx = service.begin_write().await?;
            let location = fetch_location(&mut tx, id).await?;
            match mode {
                DeleteMode::RefuseIfNotEmpty => refuse_contents(&mut tx, id).await?,
                DeleteMode::ReassignTo(target) => {
                    require(&mut tx, Entity::Location, target.0).await?;
                    refuse_cycle(&mut tx, id, target).await?;
                    move_contents(&mut tx, id, Some(target), Some(target)).await?;
                    refuse_too_deep(&mut tx).await?;
                }
                DeleteMode::Unlink => {
                    move_contents(&mut tx, id, None, location.parent_id).await?;
                }
            }
            let digests = delete_attachment_rows(&mut tx, AttachmentTarget::Location(id)).await?;
            delete_comment_rows(&mut tx, CommentTarget::Location(id)).await?;
            sqlx::query("DELETE FROM locations WHERE id = ?")
                .bind(id.0)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            service.release_blobs(digests).await;
            Ok(())
        })
        .await
    }
}

pub(super) async fn fetch_location(
    conn: &mut SqliteConnection,
    id: LocationId,
) -> ServiceResult<Location> {
    let row = sqlx::query(select_locations!("WHERE id = ?"))
        .bind(id.0)
        .fetch_optional(conn)
        .await?
        .ok_or(ServiceError::not_found(Entity::Location, id.0))?;
    Ok(location_from_row(&row)?)
}

/// Recurses once per level, which [`MAX_LOCATION_DEPTH`] bounds.
fn nodes_under(
    parent: Option<i64>,
    children: &mut HashMap<Option<i64>, Vec<(i64, String)>>,
) -> Vec<LocationNode> {
    children
        .remove(&parent)
        .into_iter()
        .flatten()
        .map(|(id, name)| LocationNode {
            id: LocationId(id),
            name,
            children: nodes_under(Some(id), children),
        })
        .collect()
}

/// Fails if `parent` is `location` or lies below it.
async fn refuse_cycle(
    conn: &mut SqliteConnection,
    location: LocationId,
    parent: LocationId,
) -> ServiceResult<()> {
    let found = sqlx::query(
        "WITH RECURSIVE ancestors (id) AS ( \
             SELECT ?1 \
             UNION \
             SELECT l.parent_id FROM locations l JOIN ancestors a ON l.id = a.id \
             WHERE l.parent_id IS NOT NULL \
         ) SELECT 1 FROM ancestors WHERE id = ?2",
    )
    .bind(parent.0)
    .bind(location.0)
    .fetch_optional(conn)
    .await?;
    match found {
        Some(_) => Err(ServiceError::Cycle { location, parent }),
        None => Ok(()),
    }
}

/// Fails if the writes so far left a location more than [`MAX_LOCATION_DEPTH`] deep.
async fn refuse_too_deep(conn: &mut SqliteConnection) -> ServiceResult<()> {
    let found = sqlx::query(
        "WITH RECURSIVE tree (id, depth) AS ( \
             SELECT id, 1 FROM locations WHERE parent_id IS NULL \
             UNION ALL \
             SELECT l.id, t.depth + 1 FROM locations l JOIN tree t ON l.parent_id = t.id \
             WHERE t.depth <= ?1 \
         ) SELECT 1 FROM tree WHERE depth > ?1 LIMIT 1",
    )
    .bind(MAX_LOCATION_DEPTH as i64)
    .fetch_optional(conn)
    .await?;
    match found {
        Some(_) => Err(ValidationError::LocationTooDeep.into()),
        None => Ok(()),
    }
}

async fn refuse_contents(conn: &mut SqliteConnection, id: LocationId) -> ServiceResult<()> {
    let row = sqlx::query(
        "SELECT (SELECT COUNT(*) FROM items WHERE location_id = ?1) AS items, \
         (SELECT COUNT(*) FROM locations WHERE parent_id = ?1) AS children",
    )
    .bind(id.0)
    .fetch_one(conn)
    .await?;
    let (items, children) = (row.try_get("items")?, row.try_get("children")?);
    if items > 0 || children > 0 {
        return Err(ServiceError::NotEmpty { items, children });
    }
    Ok(())
}

async fn move_contents(
    conn: &mut SqliteConnection,
    from: LocationId,
    items_to: Option<LocationId>,
    children_to: Option<LocationId>,
) -> ServiceResult<()> {
    sqlx::query(
        "UPDATE items SET location_id = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
         WHERE location_id = ?",
    )
    .bind(items_to.map(|id| id.0))
    .bind(from.0)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE locations SET parent_id = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
         WHERE parent_id = ?",
    )
    .bind(children_to.map(|id| id.0))
    .bind(from.0)
    .execute(conn)
    .await?;
    Ok(())
}

pub(super) fn location_from_row(row: &SqliteRow) -> Result<Location, sqlx::Error> {
    Ok(Location {
        id: LocationId(row.try_get("id")?),
        name: row.try_get("name")?,
        parent_id: row.try_get::<Option<i64>, _>("parent_id")?.map(LocationId),
        description: row.try_get("description")?,
        extra: row.try_get::<Json<_>, _>("extra")?.0,
        primary_image_id: row
            .try_get::<Option<i64>, _>("primary_image_id")?
            .map(AttachmentId),
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}
