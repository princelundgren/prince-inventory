use prince_inventory_core::{ArchivedFilter, EntityType, ItemFilter, LocationFilter};
use serde_json::Value;
use sqlx::query::Query;
use sqlx::sqlite::{Sqlite, SqliteArguments, SqliteConnection};
use sqlx::types::Json;

use super::fields::{fetch_fields, json_path};
use super::{Entity, ServiceResult, require};

/// The SQL condition on `items` that [`Conditions::bind`] fills in. It takes parameters 1 to 5, so
/// a query's own start at 6.
macro_rules! meets_filter {
    () => {
        "items.archived BETWEEN ?1 AND ?2 \
         AND (?3 IS NULL OR items.location_id IN (SELECT value FROM json_each(?3))) \
         AND NOT EXISTS (SELECT 1 FROM json_each(?4) wanted WHERE NOT EXISTS ( \
             SELECT 1 FROM item_tags \
             WHERE item_tags.item_id = items.id AND item_tags.tag_id = wanted.value)) \
         AND NOT EXISTS (SELECT 1 FROM json_each(?5) wanted WHERE NOT EXISTS ( \
             SELECT 1 FROM json_each(items.extra, wanted.value ->> 0) held \
             WHERE held.value = wanted.value ->> 1))"
    };
}
pub(super) use meets_filter;

/// An [`ItemFilter`] looked up in the database.
pub(super) struct Conditions {
    archived: (bool, bool),
    /// The locations an item can be in; `None` for any, or none at all
    locations: Option<Json<Vec<i64>>>,
    tags: Json<Vec<i64>>,
    /// Each field's JSON path and the value to find there, itself or in the list there
    fields: Json<Vec<(String, Value)>>,
}

impl Conditions {
    /// Fails for a location, tag or field that does not exist and a value its field cannot hold.
    pub(super) async fn look_up(
        conn: &mut SqliteConnection,
        filter: &ItemFilter,
    ) -> ServiceResult<Self> {
        filter.check_size()?;
        let locations = match filter.location {
            Some(location) => Some(Json(location_ids(conn, location).await?)),
            None => None,
        };
        for tag in &filter.tags {
            require(conn, Entity::Tag, tag.0).await?;
        }
        let mut fields = Vec::new();
        if !filter.fields.is_empty() {
            let definitions = fetch_fields(conn, EntityType::Item).await?;
            for field in &filter.fields {
                fields.push((json_path(&field.key), field.wanted_value(&definitions)?));
            }
        }
        Ok(Self {
            archived: archived_range(filter.archived),
            locations,
            tags: Json(filter.tags.iter().map(|tag| tag.0).collect()),
            fields: Json(fields),
        })
    }

    /// Fills in the parameters of [`meets_filter`]; called before the query's own are bound.
    pub(super) fn bind<'q>(
        &'q self,
        query: Query<'q, Sqlite, SqliteArguments>,
    ) -> Query<'q, Sqlite, SqliteArguments> {
        let (lowest, highest) = self.archived;
        query
            .bind(lowest)
            .bind(highest)
            .bind(self.locations.as_ref())
            .bind(&self.tags)
            .bind(&self.fields)
    }
}

/// The lowest and highest `archived` column value the filter lets through.
fn archived_range(filter: ArchivedFilter) -> (bool, bool) {
    match filter {
        ArchivedFilter::Exclude => (false, false),
        ArchivedFilter::Include => (false, true),
        ArchivedFilter::Only => (true, true),
    }
}

async fn location_ids(
    conn: &mut SqliteConnection,
    location: LocationFilter,
) -> ServiceResult<Vec<i64>> {
    require(conn, Entity::Location, location.id.0).await?;
    if !location.nested {
        return Ok(vec![location.id.0]);
    }
    let ids = sqlx::query_scalar(
        "WITH RECURSIVE inside (id) AS ( \
             SELECT ? UNION \
             SELECT locations.id FROM locations JOIN inside ON locations.parent_id = inside.id \
         ) SELECT id FROM inside",
    )
    .bind(location.id.0)
    .fetch_all(conn)
    .await?;
    Ok(ids)
}
