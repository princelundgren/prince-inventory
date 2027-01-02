use std::collections::HashSet;

use prince_inventory_core::{
    ItemFilter, ItemId, Page, PageRequest, Tag, TagCount, TagId, tag_name_key, validate_name,
};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::item_filter::{Conditions, meets_filter};
use super::search::{check_query_len, match_expression};
use super::{Entity, Service, ServiceError, ServiceResult, require};

impl Service {
    /// Fails with a conflict if the name is taken in any letter case.
    pub async fn create_tag(&self, name: &str) -> ServiceResult<Tag> {
        let name = validate_name(name)?;
        let id = sqlx::query("INSERT INTO tags (name, name_key) VALUES (?, ?)")
            .bind(&name)
            .bind(tag_name_key(&name))
            .execute(&self.pool)
            .await
            .map_err(|err| taken_name(err, &name))?
            .last_insert_rowid();
        Ok(Tag {
            id: TagId(id),
            name,
        })
    }

    pub async fn get_tag(&self, id: TagId) -> ServiceResult<Tag> {
        let row = sqlx::query("SELECT id, name FROM tags WHERE id = ?")
            .bind(id.0)
            .fetch_optional(&self.pool)
            .await?
            .ok_or(ServiceError::not_found(Entity::Tag, id.0))?;
        Ok(tag_from_row(&row)?)
    }

    /// Tags, ordered by name ignoring case.
    pub async fn list_tags(&self, page: PageRequest) -> ServiceResult<Page<Tag>> {
        // One snapshot for both reads, so the total agrees with the rows.
        let mut tx = self.pool.begin().await?;
        let total = sqlx::query_scalar("SELECT COUNT(*) FROM tags")
            .fetch_one(&mut *tx)
            .await?;
        let rows = sqlx::query("SELECT id, name FROM tags ORDER BY name_key LIMIT ? OFFSET ?")
            .bind(page.limit())
            .bind(page.offset())
            .fetch_all(&mut *tx)
            .await?;
        let tags = rows.iter().map(tag_from_row).collect::<Result<_, _>>()?;
        Ok(page.answer(tags, total))
    }

    pub async fn rename_tag(&self, id: TagId, name: &str) -> ServiceResult<Tag> {
        let name = validate_name(name)?;
        let updated = sqlx::query("UPDATE tags SET name = ?, name_key = ? WHERE id = ?")
            .bind(&name)
            .bind(tag_name_key(&name))
            .bind(id.0)
            .execute(&self.pool)
            .await
            .map_err(|err| taken_name(err, &name))?;
        if updated.rows_affected() == 0 {
            return Err(ServiceError::not_found(Entity::Tag, id.0));
        }
        Ok(Tag { id, name })
    }

    /// Deletes the tag and removes it from every item.
    pub async fn delete_tag(&self, id: TagId) -> ServiceResult<()> {
        let deleted = sqlx::query("DELETE FROM tags WHERE id = ?")
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        if deleted.rows_affected() == 0 {
            return Err(ServiceError::not_found(Entity::Tag, id.0));
        }
        Ok(())
    }

    /// Does nothing if the item already has the tag.
    pub async fn add_item_tag(&self, item: ItemId, tag: TagId) -> ServiceResult<()> {
        self.edit_item_tags(item, &[tag], &[]).await.map(drop)
    }

    /// Does nothing if the item does not have the tag.
    pub async fn remove_item_tag(&self, item: ItemId, tag: TagId) -> ServiceResult<()> {
        self.edit_item_tags(item, &[], &[tag]).await.map(drop)
    }

    /// Adds `add` to the item and then removes `remove`, all or none, and returns the tags it then
    /// has. Adding a tag it has and removing one it lacks do nothing.
    pub async fn edit_item_tags(
        &self,
        item: ItemId,
        add: &[TagId],
        remove: &[TagId],
    ) -> ServiceResult<Vec<Tag>> {
        let mut tx = self.begin_write().await?;
        require(&mut tx, Entity::Item, item.0).await?;
        for tag in add {
            require(&mut tx, Entity::Tag, tag.0).await?;
            sqlx::query(
                "INSERT INTO item_tags (item_id, tag_id) VALUES (?, ?) ON CONFLICT DO NOTHING",
            )
            .bind(item.0)
            .bind(tag.0)
            .execute(&mut *tx)
            .await?;
        }
        for tag in remove {
            require(&mut tx, Entity::Tag, tag.0).await?;
            sqlx::query("DELETE FROM item_tags WHERE item_id = ? AND tag_id = ?")
                .bind(item.0)
                .bind(tag.0)
                .execute(&mut *tx)
                .await?;
        }
        let tags = fetch_item_tags(&mut tx, item).await?;
        tx.commit().await?;
        Ok(tags)
    }

    /// The tags of one item, ordered by name ignoring case.
    pub async fn item_tags(&self, item: ItemId) -> ServiceResult<Vec<Tag>> {
        // One snapshot for both reads, so a deleted item can't look like an untagged one.
        let mut tx = self.pool.begin().await?;
        require(&mut tx, Entity::Item, item.0).await?;
        fetch_item_tags(&mut tx, item).await
    }

    /// Tags used by items matching `filter` and optional `query`, with their item counts, sorted
    /// by `count DESC`, then by name ignoring case. Only tags with at least one matching item are
    /// returned.
    pub async fn list_tag_counts(
        &self,
        filter: &ItemFilter,
        query: Option<&str>,
    ) -> ServiceResult<Vec<TagCount>> {
        if let Some(raw) = query {
            check_query_len(raw)?;
        }
        let mut tx = self.pool.begin().await?;
        let conditions = Conditions::look_up(&mut tx, filter).await?;
        macro_rules! tag_counts_sql {
            ($from:literal, $matches:literal) => {
                concat!(
                    "SELECT tags.id, tags.name, COUNT(DISTINCT items.id) AS count ",
                    $from,
                    " JOIN item_tags ON item_tags.item_id = items.id \
                     JOIN tags ON tags.id = item_tags.tag_id WHERE ",
                    $matches,
                    meets_filter!(),
                    " GROUP BY tags.id, tags.name \
                     ORDER BY count DESC, tags.name_key ASC, tags.name ASC"
                )
            };
        }
        let rows = match query {
            Some(raw) => {
                let Some(expression) = match_expression(raw) else {
                    return Ok(Vec::new());
                };
                let sql = tag_counts_sql!(
                    "FROM item_search JOIN items ON items.id = item_search.rowid",
                    "item_search MATCH ?12 AND "
                );
                conditions
                    .bind(sqlx::query(sql))
                    .bind(&expression)
                    .fetch_all(&mut *tx)
                    .await?
            }
            None => {
                let sql = tag_counts_sql!("FROM items", "");
                conditions
                    .bind(sqlx::query(sql))
                    .fetch_all(&mut *tx)
                    .await?
            }
        };
        let counts = rows
            .iter()
            .map(|row| {
                Ok(TagCount {
                    id: TagId(row.try_get("id")?),
                    name: row.try_get("name")?,
                    count: row.try_get("count")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        Ok(counts)
    }
}

/// Replaces the tags on `item` with the deduplicated `tags` inside an open transaction.
/// Every tag must exist.
pub(super) async fn replace_item_tags(
    conn: &mut SqliteConnection,
    item: ItemId,
    tags: &[TagId],
) -> ServiceResult<()> {
    let mut seen = HashSet::with_capacity(tags.len());
    let mut wanted = Vec::with_capacity(tags.len());
    for &tag in tags {
        if seen.insert(tag) {
            require(conn, Entity::Tag, tag.0).await?;
            wanted.push(tag);
        }
    }
    let current: HashSet<TagId> =
        sqlx::query_scalar("SELECT tag_id FROM item_tags WHERE item_id = ?")
            .bind(item.0)
            .fetch_all(&mut *conn)
            .await?
            .into_iter()
            .map(TagId)
            .collect();
    for tag in &current {
        if !seen.contains(tag) {
            sqlx::query("DELETE FROM item_tags WHERE item_id = ? AND tag_id = ?")
                .bind(item.0)
                .bind(tag.0)
                .execute(&mut *conn)
                .await?;
        }
    }
    for tag in wanted {
        if !current.contains(&tag) {
            sqlx::query("INSERT INTO item_tags (item_id, tag_id) VALUES (?, ?)")
                .bind(item.0)
                .bind(tag.0)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}

pub(super) async fn fetch_item_tags(
    conn: &mut SqliteConnection,
    item: ItemId,
) -> ServiceResult<Vec<Tag>> {
    let rows = sqlx::query(
        "SELECT t.id, t.name FROM tags t JOIN item_tags it ON it.tag_id = t.id \
         WHERE it.item_id = ? ORDER BY t.name_key",
    )
    .bind(item.0)
    .fetch_all(conn)
    .await?;
    Ok(rows.iter().map(tag_from_row).collect::<Result<_, _>>()?)
}

fn taken_name(err: sqlx::Error, name: &str) -> ServiceError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ServiceError::Conflict(format!("a tag named '{name}' already exists"))
        }
        _ => err.into(),
    }
}

pub(super) fn tag_from_row(row: &SqliteRow) -> Result<Tag, sqlx::Error> {
    Ok(Tag {
        id: TagId(row.try_get("id")?),
        name: row.try_get("name")?,
    })
}
