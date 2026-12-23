use prince_inventory_core::{Location, LocationDraft, LocationId, validate_name};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::types::Json;

use super::{Entity, Service, ServiceError, ServiceResult, require};

macro_rules! select_locations {
    ($tail:literal) => {
        concat!(
            "SELECT id, name, parent_id, description, extra, created_at, updated_at ",
            "FROM locations ",
            $tail
        )
    };
}

impl Service {
    pub async fn create_location(&self, draft: &LocationDraft) -> ServiceResult<Location> {
        let name = validate_name(&draft.name)?;
        let mut tx = self.begin_write().await?;
        // The foreign key alone would accept a row naming its own not-yet-assigned id.
        if let Some(parent) = draft.parent_id {
            require(&mut tx, Entity::Location, parent.0).await?;
        }
        let id = sqlx::query(
            "INSERT INTO locations (name, parent_id, description, extra) VALUES (?, ?, ?, ?)",
        )
        .bind(name)
        .bind(draft.parent_id.map(|id| id.0))
        .bind(&draft.description)
        .bind(Json(&draft.extra))
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
        let location = fetch_location(&mut tx, LocationId(id)).await?;
        tx.commit().await?;
        Ok(location)
    }

    pub async fn get_location(&self, id: LocationId) -> ServiceResult<Location> {
        fetch_location(&mut *self.pool.acquire().await?, id).await
    }

    /// All locations, oldest first; `parent_id` gives the tree.
    pub async fn list_locations(&self) -> ServiceResult<Vec<Location>> {
        let rows = sqlx::query(select_locations!("ORDER BY id"))
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .iter()
            .map(location_from_row)
            .collect::<Result<_, _>>()?)
    }

    /// Replaces every writable field; a parent inside the location itself is refused.
    pub async fn update_location(
        &self,
        id: LocationId,
        draft: &LocationDraft,
    ) -> ServiceResult<Location> {
        let name = validate_name(&draft.name)?;
        let mut tx = self.begin_write().await?;
        require(&mut tx, Entity::Location, id.0).await?;
        if let Some(parent) = draft.parent_id {
            require(&mut tx, Entity::Location, parent.0).await?;
            refuse_cycle(&mut tx, id, parent).await?;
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
        let location = fetch_location(&mut tx, id).await?;
        tx.commit().await?;
        Ok(location)
    }
}

async fn fetch_location(conn: &mut SqliteConnection, id: LocationId) -> ServiceResult<Location> {
    let row = sqlx::query(select_locations!("WHERE id = ?"))
        .bind(id.0)
        .fetch_optional(conn)
        .await?
        .ok_or(ServiceError::not_found(Entity::Location, id.0))?;
    Ok(location_from_row(&row)?)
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

fn location_from_row(row: &SqliteRow) -> Result<Location, sqlx::Error> {
    Ok(Location {
        id: LocationId(row.try_get("id")?),
        name: row.try_get("name")?,
        parent_id: row.try_get::<Option<i64>, _>("parent_id")?.map(LocationId),
        description: row.try_get("description")?,
        extra: row.try_get::<Json<_>, _>("extra")?.0,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}
