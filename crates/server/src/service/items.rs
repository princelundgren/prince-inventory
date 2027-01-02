use prince_inventory_core::{
    AttachmentId, AttachmentTarget, CommentTarget, EntityType, Item, ItemDraft, ItemFilter, ItemId,
    ItemPatch, ItemRanges, LabelCode, LocationId, MAX_ORDERED_PICTURES, Page, PageRequest,
    PictureId, Quantity, Span, ValidationError, check_extra_size, inline_image_mime,
    validate_description, validate_name,
};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::types::Json;

use super::attachments::{delete_attachment_rows, run_to_completion};
use super::comments::delete_comment_rows;
use super::fields::{check_record_extra_patch, extra_for_new_record};
use super::item_filter::{Conditions, meets_filter};
use super::search::{check_query_len, match_expression};
use super::tags::replace_item_tags;
use super::{Entity, Service, ServiceError, ServiceResult, require};
use crate::token::new_label_code;

macro_rules! select_items {
    ($($tail:tt)+) => {
        concat!(
            "SELECT id, code, name, description, quantity, location_id, extra, archived, picture, ",
            "(SELECT json_group_array(a.id ORDER BY a.position IS NULL, a.position, a.id) ",
            crate::service::attachments::inline_images_sql!("item", "items.id"),
            ") AS image_ids, created_at, updated_at FROM items ",
            $($tail)+
        )
    };
}
pub(super) use select_items;

impl Service {
    /// Fields with a default that `extra` leaves out are stored with it. Every key of `extra`
    /// must be an item field and its value must fit.
    pub async fn create_item(&self, draft: &ItemDraft) -> ServiceResult<Item> {
        let name = validate_name(&draft.name)?;
        validate_description(&draft.description)?;
        let mut tx = self.begin_write().await?;
        let extra = extra_for_new_record(&mut tx, EntityType::Item, &draft.extra).await?;
        let id = sqlx::query(
            "INSERT INTO items (code, name, description, quantity, location_id, extra, archived, \
             picture) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new_label_code()?.as_str())
        .bind(name)
        .bind(&draft.description)
        .bind(draft.quantity.get())
        .bind(draft.location_id.map(|id| id.0))
        .bind(Json(&extra))
        .bind(draft.archived)
        .bind(draft.picture.as_ref().map(PictureId::as_str))
        .execute(&mut *tx)
        .await
        .map_err(|err| missing_location(err, draft.location_id))?
        .last_insert_rowid();
        let item_id = ItemId(id);
        if !draft.tag_ids.is_empty() {
            replace_item_tags(&mut tx, item_id, &draft.tag_ids).await?;
        }
        let item = fetch_item(&mut tx, item_id).await?;
        tx.commit().await?;
        Ok(item)
    }

    pub async fn get_item(&self, id: ItemId) -> ServiceResult<Item> {
        fetch_item(&mut *self.pool.acquire().await?, id).await
    }

    pub async fn item_by_code(&self, code: &LabelCode) -> ServiceResult<Item> {
        let row = sqlx::query(select_items!("WHERE code = ?"))
            .bind(code.as_str())
            .fetch_optional(&self.pool)
            .await?
            .ok_or(ServiceError::CodeNotFound)?;
        Ok(item_from_row(&row)?)
    }

    /// Items that meet the filter, newest first.
    pub async fn list_items(
        &self,
        filter: &ItemFilter,
        page: PageRequest,
    ) -> ServiceResult<Page<Item>> {
        // One snapshot for every read, so the total agrees with the rows.
        let mut tx = self.pool.begin().await?;
        let conditions = Conditions::look_up(&mut tx, filter).await?;
        let count = concat!("SELECT COUNT(*) FROM items WHERE ", meets_filter!());
        let total = conditions
            .bind(sqlx::query(count))
            .fetch_one(&mut *tx)
            .await?
            .try_get(0)?;
        let select = select_items!(
            "WHERE ",
            meets_filter!(),
            " ORDER BY items.id DESC LIMIT ?16 OFFSET ?17"
        );
        let rows = conditions
            .bind(sqlx::query(select))
            .bind(page.limit())
            .bind(page.offset())
            .fetch_all(&mut *tx)
            .await?;
        let items = rows.iter().map(item_from_row).collect::<Result<_, _>>()?;
        Ok(page.answer(items, total))
    }

    /// The lowest and highest quantity, creation time and update time among the items matching
    /// `filter` and the optional `query`.
    pub async fn item_ranges(
        &self,
        filter: &ItemFilter,
        query: Option<&str>,
    ) -> ServiceResult<ItemRanges> {
        if let Some(raw) = query {
            check_query_len(raw)?;
        }
        let mut tx = self.pool.begin().await?;
        let conditions = Conditions::look_up(&mut tx, filter).await?;
        macro_rules! ranges_sql {
            ($from:literal, $matches:literal) => {
                concat!(
                    "SELECT MIN(items.quantity), MAX(items.quantity), \
                     MIN(items.created_at), MAX(items.created_at), \
                     MIN(items.updated_at), MAX(items.updated_at) ",
                    $from,
                    " WHERE ",
                    $matches,
                    meets_filter!()
                )
            };
        }
        let row = match query {
            Some(raw) => {
                let Some(expression) = match_expression(raw) else {
                    return Ok(ItemRanges {
                        quantity: None,
                        created_at: None,
                        updated_at: None,
                    });
                };
                let sql = ranges_sql!(
                    "FROM item_search JOIN items ON items.id = item_search.rowid",
                    "item_search MATCH ?16 AND "
                );
                conditions
                    .bind(sqlx::query(sql))
                    .bind(&expression)
                    .fetch_one(&mut *tx)
                    .await?
            }
            None => {
                let sql = ranges_sql!("FROM items", "");
                conditions
                    .bind(sqlx::query(sql))
                    .fetch_one(&mut *tx)
                    .await?
            }
        };
        let time = |low, high| -> sqlx::Result<Option<Span<String>>> {
            let low: Option<String> = row.try_get(low)?;
            let high: Option<String> = row.try_get(high)?;
            Ok(low.zip(high).map(|(low, high)| Span { low, high }))
        };
        let lowest: Option<i64> = row.try_get(0)?;
        let highest: Option<i64> = row.try_get(1)?;
        Ok(ItemRanges {
            quantity: lowest.zip(highest).map(|(low, high)| Span { low, high }),
            created_at: time(2, 3)?,
            updated_at: time(4, 5)?,
        })
    }

    /// Changes what the patch names and leaves the rest, a concurrently adjusted quantity
    /// included. Only what a patch of `extra` names is checked, and no default is filled in. An
    /// empty patch changes nothing, the timestamp included.
    pub async fn patch_item(&self, id: ItemId, patch: &ItemPatch) -> ServiceResult<Item> {
        if patch.is_empty() {
            return self.get_item(id).await;
        }
        let mut tx = self.begin_write().await?;
        let draft = patch.apply(&fetch_item(&mut tx, id).await?)?;
        if let Some(order) = &patch.picture_attachment_ids {
            order_pictures(&mut tx, id, order).await?;
        }
        let name = validate_name(&draft.name)?;
        validate_description(&draft.description)?;
        if let Some(extra) = &patch.extra
            && !extra.is_empty()
        {
            check_record_extra_patch(&mut tx, EntityType::Item, extra).await?;
            // Only a patch of `extra`, so a record already over the limit can still be edited.
            check_extra_size(&draft.extra)?;
        }
        sqlx::query(
            "UPDATE items SET name = ?, description = ?, quantity = COALESCE(?, quantity), \
             location_id = ?, extra = ?, archived = ?, picture = ?, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?",
        )
        .bind(name)
        .bind(&draft.description)
        .bind(patch.quantity.map(Quantity::get))
        .bind(draft.location_id.map(|id| id.0))
        .bind(Json(&draft.extra))
        .bind(draft.archived)
        .bind(draft.picture.as_ref().map(PictureId::as_str))
        .bind(id.0)
        .execute(&mut *tx)
        .await
        .map_err(|err| missing_location(err, draft.location_id))?;
        if let Some(tag_ids) = &patch.tag_ids {
            replace_item_tags(&mut tx, id, tag_ids).await?;
        }
        let item = fetch_item(&mut tx, id).await?;
        tx.commit().await?;
        Ok(item)
    }

    /// Deletes the item with its attachments and comments.
    pub async fn delete_item(&self, id: ItemId) -> ServiceResult<()> {
        let service = self.clone();
        run_to_completion(async move {
            let _guard = service.blobs.lock().await;
            let mut tx = service.begin_write().await?;
            require(&mut tx, Entity::Item, id.0).await?;
            let digests = delete_attachment_rows(&mut tx, AttachmentTarget::Item(id)).await?;
            sqlx::query("DELETE FROM items WHERE id = ?")
                .bind(id.0)
                .execute(&mut *tx)
                .await?;
            // After the item, or each deleted comment would index the item for search again.
            delete_comment_rows(&mut tx, CommentTarget::Item(id)).await?;
            tx.commit().await?;
            service.release_blobs(digests).await;
            Ok(())
        })
        .await
    }

    /// Adds `delta` to the quantity; a result below zero or above `i64::MAX` changes nothing.
    /// A `delta` of zero leaves the item as it is, its timestamp included.
    pub async fn adjust_quantity(&self, id: ItemId, delta: i64) -> ServiceResult<Item> {
        if delta == 0 {
            return self.get_item(id).await;
        }
        let mut tx = self.begin_write().await?;
        // The bounds are checked without computing an overflowing sum, which SQLite turns into a float.
        let updated = sqlx::query(
            "UPDATE items SET quantity = quantity + ?1, \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE id = ?2 AND CASE WHEN ?1 > 0 THEN quantity <= 9223372036854775807 - ?1 \
             ELSE quantity + ?1 >= 0 END",
        )
        .bind(delta)
        .bind(id.0)
        .execute(&mut *tx)
        .await?;
        let item = fetch_item(&mut tx, id).await?;
        if updated.rows_affected() == 0 {
            let available = item.quantity.get();
            return Err(if delta < 0 {
                ServiceError::InsufficientQuantity { available, delta }
            } else {
                ServiceError::QuantityOverflow { available, delta }
            });
        }
        tx.commit().await?;
        Ok(item)
    }
}

pub(super) async fn fetch_item(conn: &mut SqliteConnection, id: ItemId) -> ServiceResult<Item> {
    let row = sqlx::query(select_items!("WHERE id = ?"))
        .bind(id.0)
        .fetch_optional(conn)
        .await?
        .ok_or(ServiceError::not_found(Entity::Item, id.0))?;
    Ok(item_from_row(&row)?)
}

/// Gives `order` the first positions, in its order, and takes the item's other images out of it.
async fn order_pictures(
    conn: &mut SqliteConnection,
    item: ItemId,
    order: &[AttachmentId],
) -> ServiceResult<()> {
    for attachment in order {
        require_item_image(conn, item, *attachment).await?;
    }
    sqlx::query(
        "UPDATE attachments SET position = NULL WHERE entity_type = 'item' AND entity_id = ?",
    )
    .bind(item.0)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE attachments SET position = listed.key FROM json_each(?) AS listed \
         WHERE attachments.id = listed.value",
    )
    .bind(Json(order))
    .execute(conn)
    .await?;
    Ok(())
}

async fn require_item_image(
    conn: &mut SqliteConnection,
    item: ItemId,
    attachment: AttachmentId,
) -> ServiceResult<()> {
    let mime: Option<String> = sqlx::query_scalar(
        "SELECT mime_type FROM attachments WHERE id = ? AND entity_type = 'item' AND entity_id = ?",
    )
    .bind(attachment.0)
    .bind(item.0)
    .fetch_optional(conn)
    .await?;
    if mime.as_deref().and_then(inline_image_mime).is_none() {
        return Err(ValidationError::NotAnItemImage(attachment.0).into());
    }
    Ok(())
}

/// The location is the only foreign key an item write can violate.
fn missing_location(err: sqlx::Error, location: Option<LocationId>) -> ServiceError {
    match (&err, location) {
        (sqlx::Error::Database(db), Some(id)) if db.is_foreign_key_violation() => {
            ServiceError::not_found(Entity::Location, id.0)
        }
        _ => err.into(),
    }
}

pub(super) fn item_from_row(row: &SqliteRow) -> Result<Item, sqlx::Error> {
    let mut image_ids = row.try_get::<Json<Vec<AttachmentId>>, _>("image_ids")?.0;
    image_ids.truncate(MAX_ORDERED_PICTURES);
    Ok(Item {
        id: ItemId(row.try_get("id")?),
        code: Some(
            LabelCode::try_from(row.try_get::<String, _>("code")?)
                .map_err(|err| sqlx::Error::Decode(Box::new(err)))?,
        ),
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        quantity: Quantity::new(row.try_get("quantity")?)
            .map_err(|err| sqlx::Error::Decode(Box::new(err)))?,
        location_id: row
            .try_get::<Option<i64>, _>("location_id")?
            .map(LocationId),
        extra: row.try_get::<Json<_>, _>("extra")?.0,
        archived: row.try_get("archived")?,
        picture: row
            .try_get::<Option<String>, _>("picture")?
            .map(PictureId::try_from)
            .transpose()
            .map_err(|err| sqlx::Error::Decode(Box::new(err)))?,
        primary_image_id: image_ids.first().copied(),
        image_ids,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}
