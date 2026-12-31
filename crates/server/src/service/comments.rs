use prince_inventory_core::{
    Comment, CommentAuthor, CommentId, CommentTarget, ItemId, LocationId, Page, PageRequest,
    PersonId, validate_comment,
};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::{Entity, Service, ServiceError, ServiceResult, require};

macro_rules! select_comments {
    ($tail:literal) => {
        concat!(
            "SELECT id, entity_type, entity_id, body, created_at, updated_at, author_id, \
             (SELECT name FROM users WHERE users.id = comments.author_id) AS author_name, \
             (SELECT removed_at IS NOT NULL FROM users WHERE users.id = comments.author_id) \
             AS author_removed FROM comments ",
            $tail
        )
    };
}
pub(super) use select_comments;

impl Service {
    /// Adds a timestamped comment without an author to an item or a location.
    pub async fn create_comment(
        &self,
        target: CommentTarget,
        body: &str,
    ) -> ServiceResult<Comment> {
        self.create_comment_by(None, target, body).await
    }

    /// Adds a timestamped comment by `author` to an item or a location.
    pub async fn create_comment_by(
        &self,
        author: Option<PersonId>,
        target: CommentTarget,
        body: &str,
    ) -> ServiceResult<Comment> {
        let body = validate_comment(body)?;
        let mut tx = self.begin_write().await?;
        require(&mut tx, entity_of(target), target.entity_id()).await?;
        let id = sqlx::query(
            "INSERT INTO comments (entity_type, entity_id, body, author_id) VALUES (?, ?, ?, ?)",
        )
        .bind(target.entity_type().as_str())
        .bind(target.entity_id())
        .bind(body)
        .bind(author.map(|author| author.0))
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        let comment = fetch_comment(&mut tx, CommentId(id)).await?;
        tx.commit().await?;
        Ok(comment)
    }

    pub async fn get_comment(&self, id: CommentId) -> ServiceResult<Comment> {
        fetch_comment(&mut *self.pool.acquire().await?, id).await
    }

    /// The comments of one item or location, oldest first.
    pub async fn list_comments(
        &self,
        target: CommentTarget,
        page: PageRequest,
    ) -> ServiceResult<Page<Comment>> {
        // One snapshot for all reads, so a deleted target can't look like an empty one.
        let mut tx = self.pool.begin().await?;
        require(&mut tx, entity_of(target), target.entity_id()).await?;
        let total = sqlx::query_scalar(
            "SELECT COUNT(*) FROM comments WHERE entity_type = ? AND entity_id = ?",
        )
        .bind(target.entity_type().as_str())
        .bind(target.entity_id())
        .fetch_one(&mut *tx)
        .await?;
        let rows = sqlx::query(select_comments!(
            "WHERE entity_type = ? AND entity_id = ? ORDER BY id LIMIT ? OFFSET ?"
        ))
        .bind(target.entity_type().as_str())
        .bind(target.entity_id())
        .bind(page.limit())
        .bind(page.offset())
        .fetch_all(&mut *tx)
        .await?;
        let comments = rows
            .iter()
            .map(comment_from_row)
            .collect::<Result<_, _>>()?;
        Ok(page.answer(comments, total))
    }

    /// Changes the body of an existing comment. An unchanged body leaves the timestamp as it is.
    pub async fn edit_comment(&self, id: CommentId, body: &str) -> ServiceResult<Comment> {
        let body = validate_comment(body)?;
        let mut tx = self.begin_write().await?;
        let existing = fetch_comment(&mut tx, id).await?;
        if body == existing.body {
            return Ok(existing);
        }
        sqlx::query(
            "UPDATE comments SET body = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             WHERE id = ?",
        )
        .bind(body)
        .bind(id.0)
        .execute(&mut *tx)
        .await?;
        let comment = fetch_comment(&mut tx, id).await?;
        tx.commit().await?;
        Ok(comment)
    }

    pub async fn delete_comment(&self, id: CommentId) -> ServiceResult<()> {
        let deleted = sqlx::query("DELETE FROM comments WHERE id = ?")
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        if deleted.rows_affected() == 0 {
            return Err(ServiceError::not_found(Entity::Comment, id.0));
        }
        Ok(())
    }
}

pub(super) async fn delete_comment_rows(
    conn: &mut SqliteConnection,
    target: CommentTarget,
) -> ServiceResult<()> {
    sqlx::query("DELETE FROM comments WHERE entity_type = ? AND entity_id = ?")
        .bind(target.entity_type().as_str())
        .bind(target.entity_id())
        .execute(conn)
        .await?;
    Ok(())
}

fn entity_of(target: CommentTarget) -> Entity {
    match target {
        CommentTarget::Item(_) => Entity::Item,
        CommentTarget::Location(_) => Entity::Location,
    }
}

async fn fetch_comment(conn: &mut SqliteConnection, id: CommentId) -> ServiceResult<Comment> {
    let row = sqlx::query(select_comments!("WHERE id = ?"))
        .bind(id.0)
        .fetch_optional(conn)
        .await?
        .ok_or(ServiceError::not_found(Entity::Comment, id.0))?;
    Ok(comment_from_row(&row)?)
}

pub(super) fn comment_from_row(row: &SqliteRow) -> Result<Comment, sqlx::Error> {
    let entity_id = row.try_get("entity_id")?;
    let author = match row.try_get("author_id")? {
        Some(id) => Some(CommentAuthor {
            id: PersonId(id),
            name: row.try_get("author_name")?,
            removed: row.try_get("author_removed")?,
        }),
        None => None,
    };
    Ok(Comment {
        id: CommentId(row.try_get("id")?),
        target: match row.try_get("entity_type")? {
            "item" => CommentTarget::Item(ItemId(entity_id)),
            "location" => CommentTarget::Location(LocationId(entity_id)),
            other => return Err(sqlx::Error::Decode(other.into())),
        },
        body: row.try_get("body")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        author,
    })
}
