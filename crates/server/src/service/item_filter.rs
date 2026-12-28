use std::collections::BTreeMap;

use prince_inventory_core::{ArchivedFilter, EntityType, ItemFilter, LocationFilter, TagMode};
use serde_json::Value;
use sqlx::query::Query;
use sqlx::sqlite::{Sqlite, SqliteArguments, SqliteConnection};
use sqlx::types::Json;

use super::fields::{fetch_fields, json_path};
use super::{Entity, ServiceResult, require};

/// The SQL condition on `items` that [`Conditions::bind`] fills in. It takes parameters 1 to 6, so
/// a query's own start at 7.
macro_rules! meets_filter {
    () => {
        "items.archived BETWEEN ?1 AND ?2 \
         AND (?3 IS NULL OR items.location_id IN (SELECT value FROM json_each(?3))) \
         AND CASE WHEN ?5 THEN ( \
             json_array_length(?4) = 0 OR EXISTS ( \
                 SELECT 1 FROM item_tags \
                 WHERE item_tags.item_id = items.id \
                   AND item_tags.tag_id IN (SELECT value FROM json_each(?4))) \
         ) ELSE ( \
             NOT EXISTS (SELECT 1 FROM json_each(?4) wanted WHERE NOT EXISTS ( \
                 SELECT 1 FROM item_tags \
                 WHERE item_tags.item_id = items.id AND item_tags.tag_id = wanted.value)) \
         ) END \
         AND NOT EXISTS (SELECT 1 FROM json_each(?6) wanted WHERE NOT EXISTS ( \
             SELECT 1 FROM json_each(items.extra, wanted.value ->> 0) held \
             WHERE EXISTS ( \
                 SELECT 1 FROM json_each(wanted.value, '$[1]') candidate \
                 WHERE held.value = candidate.value)))"
    };
}
pub(super) use meets_filter;

/// An [`ItemFilter`] looked up in the database.
pub(super) struct Conditions {
    archived: (bool, bool),
    /// The locations an item can be in; `None` for any, or none at all
    locations: Option<Json<Vec<i64>>>,
    tags: Json<Vec<i64>>,
    /// True for [`TagMode::Any`], false for [`TagMode::All`]
    tag_any: bool,
    /// Each field's JSON path and the list of accepted values (OR within a key, AND across keys)
    fields: Json<Vec<(String, Vec<Value>)>>,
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
        let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        if !filter.fields.is_empty() {
            let definitions = fetch_fields(conn, EntityType::Item).await?;
            for field in &filter.fields {
                let wanted = field.wanted_value(&definitions)?;
                grouped
                    .entry(json_path(&field.key))
                    .or_default()
                    .push(wanted);
            }
        }
        let fields: Vec<(String, Vec<Value>)> = grouped.into_iter().collect();
        Ok(Self {
            archived: archived_range(filter.archived),
            locations,
            tags: Json(filter.tags.iter().map(|tag| tag.0).collect()),
            tag_any: filter.tag_mode == TagMode::Any,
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
            .bind(self.tag_any)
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
