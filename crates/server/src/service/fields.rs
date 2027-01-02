use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz::Offset;
use prince_inventory_core::{
    EntityType, FieldDefinition, FieldDeleteMode, FieldDraft, FieldKey, FieldPreset, FieldType,
    FieldValueCount, ItemFilter, MAX_FIELDS_PER_ENTITY, ValidationError, check_extra,
    check_extra_patch, check_extra_size,
};
use serde_json::{Map, Value};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::types::Json;

use super::item_filter::{Conditions, meets_filter};
use super::search::{check_query_len, match_expression};
use super::{Service, ServiceError, ServiceResult};

macro_rules! select_fields {
    ($tail:literal) => {
        concat!(
            "SELECT entity_type, key, name, field_type, unit, default_value, choices, ",
            "multi_choice, sort_order FROM extra_field_definitions ",
            $tail
        )
    };
}
pub(super) use select_fields;

macro_rules! field_values_sql {
    ($id:literal, $json_expr:literal, $($from_where:expr),+) => {
        concat!(
            "SELECT val, COUNT(DISTINCT id) AS count FROM ( \
                 SELECT ", $id, " AS id, \
                     CASE held.type \
                         WHEN 'true' THEN 'true' \
                         WHEN 'false' THEN 'false' \
                         WHEN 'integer' THEN ", $json_expr, " \
                         WHEN 'real' THEN ", $json_expr, " \
                         ELSE CAST(held.value AS TEXT) \
                     END AS val ",
            $($from_where),+,
            " ) WHERE TRIM(val) != '' \
             GROUP BY val \
             ORDER BY count DESC, LOWER(val) ASC, val ASC"
        )
    };
}

impl Service {
    /// Fails with a conflict if the entity type already has the key, and is refused once it has
    /// [`MAX_FIELDS_PER_ENTITY`] fields. No record is changed: a default only fills in records
    /// created afterwards.
    pub async fn create_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
        draft: &FieldDraft,
    ) -> ServiceResult<FieldDefinition> {
        let draft = draft.validate()?;
        let mut tx = self.begin_write().await?;
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM extra_field_definitions WHERE entity_type = ?",
        )
        .bind(entity.as_str())
        .fetch_one(&mut *tx)
        .await?;
        if count >= MAX_FIELDS_PER_ENTITY as i64 {
            return Err(ValidationError::TooManyFields.into());
        }
        insert_field(&mut tx, entity, key, &draft).await?;
        let field = fetch_field(&mut tx, entity, key).await?;
        tx.commit().await?;
        Ok(field)
    }

    pub async fn get_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
    ) -> ServiceResult<FieldDefinition> {
        fetch_field(&mut *self.pool.acquire().await?, entity, key).await
    }

    /// The entity type's fields by `sort_order`, then key.
    pub async fn list_fields(&self, entity: EntityType) -> ServiceResult<Vec<FieldDefinition>> {
        fetch_fields(&mut *self.pool.acquire().await?, entity).await
    }

    /// Distinct non-empty stored values of a field with their record counts, sorted by
    /// `count DESC, LOWER(value) ASC`. Multi-choice JSON arrays are exploded so each choice is
    /// counted on its own, and booleans are formatted as `"true"` and `"false"`.
    ///
    /// For item fields, `filter` and `query` scope which items count (excluding archived items by
    /// default). Passing either for a location field is refused.
    pub async fn list_field_values(
        &self,
        entity: EntityType,
        key: &FieldKey,
        filter: Option<&ItemFilter>,
        query: Option<&str>,
    ) -> ServiceResult<Vec<FieldValueCount>> {
        let path = json_path(key);
        let (field_type, rows) = match entity {
            EntityType::Location => {
                if filter.is_some() || query.is_some() {
                    return Err(ValidationError::LocationFieldFiltersNotAllowed.into());
                }
                let mut tx = self.pool.begin().await?;
                let field = fetch_field(&mut tx, entity, key).await?;
                let rows = sqlx::query(field_values_sql!(
                    "locations.id",
                    "locations.extra -> ?1",
                    "FROM locations, json_each(locations.extra, ?1) AS held \
                     WHERE locations.extra -> ?1 IS NOT NULL AND held.type != 'null'"
                ))
                .bind(&path)
                .fetch_all(&mut *tx)
                .await?;
                (field.field.field_type, rows)
            }
            EntityType::Item => {
                if let Some(raw) = query {
                    check_query_len(raw)?;
                }
                let mut tx = self.pool.begin().await?;
                let field = fetch_field(&mut tx, entity, key).await?;
                let default_filter = ItemFilter::default();
                let conditions =
                    Conditions::look_up(&mut tx, filter.unwrap_or(&default_filter)).await?;
                let rows = match query {
                    Some(raw) => {
                        let Some(expression) = match_expression(raw) else {
                            return Ok(Vec::new());
                        };
                        let sql = field_values_sql!(
                            "items.id",
                            "items.extra -> ?16",
                            "FROM item_search \
                             JOIN items ON items.id = item_search.rowid \
                             JOIN json_each(items.extra, ?16) AS held \
                             WHERE item_search MATCH ?17 \
                               AND items.extra -> ?16 IS NOT NULL \
                               AND held.type != 'null' \
                               AND ",
                            meets_filter!()
                        );
                        conditions
                            .bind(sqlx::query(sql))
                            .bind(&path)
                            .bind(&expression)
                            .fetch_all(&mut *tx)
                            .await?
                    }
                    None => {
                        let sql = field_values_sql!(
                            "items.id",
                            "items.extra -> ?16",
                            "FROM items, json_each(items.extra, ?16) AS held \
                             WHERE items.extra -> ?16 IS NOT NULL \
                               AND held.type != 'null' \
                               AND ",
                            meets_filter!()
                        );
                        conditions
                            .bind(sqlx::query(sql))
                            .bind(&path)
                            .fetch_all(&mut *tx)
                            .await?
                    }
                };
                (field.field.field_type, rows)
            }
        };
        let values = rows
            .iter()
            .map(|row| {
                Ok(FieldValueCount {
                    value: row.try_get("val")?,
                    count: row.try_get("count")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        if field_type == FieldType::Float {
            return Ok(merge_float_values(values));
        }
        Ok(values)
    }

    /// Adds the preset's item fields after the existing ones and returns them. All are added or
    /// none: a key that already exists is a conflict, and a preset that would pass the field limit is
    /// refused.
    pub async fn apply_field_preset(
        &self,
        preset: FieldPreset,
    ) -> ServiceResult<Vec<FieldDefinition>> {
        let mut fields = preset.fields();
        let mut tx = self.begin_write().await?;
        let existing = fetch_fields(&mut tx, EntityType::Item).await?;
        if existing.len() + fields.len() > MAX_FIELDS_PER_ENTITY {
            return Err(ValidationError::TooManyFields.into());
        }
        let after_last = existing
            .last()
            .map_or(0, |last| last.field.sort_order.saturating_add(1));
        for definition in &mut fields {
            definition.field.sort_order = after_last.saturating_add(definition.field.sort_order);
            insert_field(
                &mut tx,
                definition.entity_type,
                &definition.key,
                &definition.field,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(fields)
    }

    /// Replaces every writable part of the field, and is refused unless every value records hold
    /// for it, archived items included, fits the new definition. No record is changed.
    pub async fn update_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
        draft: &FieldDraft,
    ) -> ServiceResult<FieldDefinition> {
        let draft = draft.validate()?;
        let mut tx = self.begin_write().await?;
        fetch_field(&mut tx, entity, key).await?;
        let unfit = fetch_values(&mut tx, entity, key)
            .await?
            .iter()
            .filter(|value| draft.check_value(key, value).is_err())
            .count();
        if unfit > 0 {
            return Err(ServiceError::IncompatibleValues {
                entity,
                key: key.clone(),
                count: unfit as u64,
            });
        }
        sqlx::query(
            "UPDATE extra_field_definitions SET name = ?, field_type = ?, unit = ?, \
             default_value = ?, choices = ?, multi_choice = ?, sort_order = ? \
             WHERE entity_type = ? AND key = ?",
        )
        .bind(&draft.name)
        .bind(draft.field_type.as_str())
        .bind(&draft.unit)
        .bind(draft.default_value.as_ref().map(Json))
        .bind((!draft.choices.is_empty()).then_some(Json(&draft.choices)))
        .bind(draft.multi_choice)
        .bind(draft.sort_order)
        .bind(entity.as_str())
        .bind(key.as_str())
        .execute(&mut *tx)
        .await?;
        let field = fetch_field(&mut tx, entity, key).await?;
        tx.commit().await?;
        Ok(field)
    }

    /// Gives the entity type's fields this order. Fails with a conflict unless `keys` names each of
    /// them once, so a field added or deleted meanwhile is never lost from sight.
    pub async fn reorder_fields(
        &self,
        entity: EntityType,
        keys: &[FieldKey],
    ) -> ServiceResult<Vec<FieldDefinition>> {
        let mut tx = self.begin_write().await?;
        let stored = fetch_fields(&mut tx, entity).await?;
        if keys.len() != stored.len() || !stored.iter().all(|field| keys.contains(&field.key)) {
            return Err(ServiceError::Conflict(format!(
                "the {} fields may have changed: the order must name each of them once",
                entity.as_str()
            )));
        }
        for (sort_order, key) in (0_i64..).zip(keys) {
            sqlx::query(
                "UPDATE extra_field_definitions SET sort_order = ? \
                 WHERE entity_type = ? AND key = ?",
            )
            .bind(sort_order)
            .bind(entity.as_str())
            .bind(key.as_str())
            .execute(&mut *tx)
            .await?;
        }
        let fields = fetch_fields(&mut tx, entity).await?;
        tx.commit().await?;
        Ok(fields)
    }

    /// Returns how many records lost a value, archived items included; their `updated_at` moves.
    pub async fn delete_field(
        &self,
        entity: EntityType,
        key: &FieldKey,
        mode: FieldDeleteMode,
    ) -> ServiceResult<u64> {
        let mut tx = self.begin_write().await?;
        fetch_field(&mut tx, entity, key).await?;
        let discarded = match mode {
            FieldDeleteMode::RefuseIfUsed => {
                let count = count_values(&mut tx, entity, key).await?;
                if count > 0 {
                    return Err(ServiceError::FieldHasValues {
                        entity,
                        key: key.clone(),
                        count,
                    });
                }
                0
            }
            FieldDeleteMode::DiscardValues => discard_values(&mut tx, entity, key).await?,
        };
        sqlx::query("DELETE FROM extra_field_definitions WHERE entity_type = ? AND key = ?")
            .bind(entity.as_str())
            .bind(key.as_str())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(discarded)
    }
}

/// The value of every record of the entity type that has one for `key`.
async fn fetch_values(
    conn: &mut SqliteConnection,
    entity: EntityType,
    key: &FieldKey,
) -> ServiceResult<Vec<Value>> {
    let sql = match entity {
        EntityType::Item => "SELECT extra -> ?1 FROM items WHERE extra -> ?1 IS NOT NULL",
        EntityType::Location => "SELECT extra -> ?1 FROM locations WHERE extra -> ?1 IS NOT NULL",
    };
    let values: Vec<Json<Value>> = sqlx::query_scalar(sql)
        .bind(json_path(key))
        .fetch_all(conn)
        .await?;
    Ok(values.into_iter().map(|json| json.0).collect())
}

async fn count_values(
    conn: &mut SqliteConnection,
    entity: EntityType,
    key: &FieldKey,
) -> ServiceResult<u64> {
    let sql = match entity {
        EntityType::Item => "SELECT COUNT(*) FROM items WHERE extra -> ?1 IS NOT NULL",
        EntityType::Location => "SELECT COUNT(*) FROM locations WHERE extra -> ?1 IS NOT NULL",
    };
    Ok(sqlx::query_scalar(sql)
        .bind(json_path(key))
        .fetch_one(conn)
        .await?)
}

async fn discard_values(
    conn: &mut SqliteConnection,
    entity: EntityType,
    key: &FieldKey,
) -> ServiceResult<u64> {
    let sql = match entity {
        EntityType::Item => {
            "UPDATE items SET extra = json_remove(extra, ?1), \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE extra -> ?1 IS NOT NULL"
        }
        EntityType::Location => {
            "UPDATE locations SET extra = json_remove(extra, ?1), \
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE extra -> ?1 IS NOT NULL"
        }
    };
    let updated = sqlx::query(sql).bind(json_path(key)).execute(conn).await?;
    Ok(updated.rows_affected())
}

/// Keys hold only letters, digits and underscores, so none needs quoting in a path.
pub(super) fn json_path(key: &FieldKey) -> String {
    format!("$.{}", key.as_str())
}

/// The `extra` to store for a new record: left-out fields get their default, then all is checked.
pub(super) async fn extra_for_new_record(
    conn: &mut SqliteConnection,
    entity: EntityType,
    extra: &Map<String, Value>,
) -> ServiceResult<Map<String, Value>> {
    let definitions = fetch_fields(conn, entity).await?;
    Ok(complete_extra(&definitions, extra.clone())?)
}

/// As [`extra_for_new_record`], with the definitions at hand.
pub(super) fn complete_extra(
    definitions: &[FieldDefinition],
    mut extra: Map<String, Value>,
) -> Result<Map<String, Value>, ValidationError> {
    let today = Offset::UTC.to_datetime(Timestamp::now()).date();
    for definition in definitions {
        if let Some(default) = definition.field.default_on(today) {
            extra.entry(definition.key.as_str()).or_insert(default);
        }
    }
    check_extra(definitions, &extra)?;
    check_extra_size(&extra)?;
    Ok(extra)
}

pub(super) async fn check_record_extra_patch(
    conn: &mut SqliteConnection,
    entity: EntityType,
    patch: &Map<String, Value>,
) -> ServiceResult<()> {
    let definitions = fetch_fields(conn, entity).await?;
    Ok(check_extra_patch(&definitions, patch)?)
}

pub(super) async fn insert_field(
    conn: &mut SqliteConnection,
    entity: EntityType,
    key: &FieldKey,
    draft: &FieldDraft,
) -> ServiceResult<()> {
    sqlx::query(
        "INSERT INTO extra_field_definitions (entity_type, key, name, field_type, unit, \
         default_value, choices, multi_choice, sort_order) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(entity.as_str())
    .bind(key.as_str())
    .bind(&draft.name)
    .bind(draft.field_type.as_str())
    .bind(&draft.unit)
    .bind(draft.default_value.as_ref().map(Json))
    .bind((!draft.choices.is_empty()).then_some(Json(&draft.choices)))
    .bind(draft.multi_choice)
    .bind(draft.sort_order)
    .execute(conn)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => ServiceError::Conflict(format!(
            "{} field '{}' already exists",
            entity.as_str(),
            key.as_str()
        )),
        _ => err.into(),
    })?;
    Ok(())
}

async fn fetch_field(
    conn: &mut SqliteConnection,
    entity: EntityType,
    key: &FieldKey,
) -> ServiceResult<FieldDefinition> {
    let row = sqlx::query(select_fields!("WHERE entity_type = ? AND key = ?"))
        .bind(entity.as_str())
        .bind(key.as_str())
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| ServiceError::FieldNotFound {
            entity,
            key: key.clone(),
        })?;
    Ok(field_from_row(&row)?)
}

pub(super) async fn fetch_fields(
    conn: &mut SqliteConnection,
    entity: EntityType,
) -> ServiceResult<Vec<FieldDefinition>> {
    let rows = sqlx::query(select_fields!(
        "WHERE entity_type = ? ORDER BY sort_order, key"
    ))
    .bind(entity.as_str())
    .fetch_all(conn)
    .await?;
    Ok(rows.iter().map(field_from_row).collect::<Result<_, _>>()?)
}

pub(super) fn field_from_row(row: &SqliteRow) -> Result<FieldDefinition, sqlx::Error> {
    let decode = |err: ValidationError| sqlx::Error::Decode(Box::new(err));
    Ok(FieldDefinition {
        entity_type: match row.try_get("entity_type")? {
            "item" => EntityType::Item,
            "location" => EntityType::Location,
            other => {
                return Err(sqlx::Error::Decode(
                    format!("unexpected entity type '{other}'").into(),
                ));
            }
        },
        key: FieldKey::parse(row.try_get("key")?).map_err(decode)?,
        field: FieldDraft {
            name: row.try_get("name")?,
            field_type: FieldType::parse(row.try_get("field_type")?).map_err(decode)?,
            unit: row.try_get("unit")?,
            default_value: row
                .try_get::<Option<Json<_>>, _>("default_value")?
                .map(|json| json.0),
            choices: row
                .try_get::<Option<Json<_>>, _>("choices")?
                .map(|json| json.0)
                .unwrap_or_default(),
            multi_choice: row.try_get("multi_choice")?,
            sort_order: row.try_get("sort_order")?,
        },
    })
}

/// Canonical text for a JSON number stored in a float field: exact `i64`/`u64` text for whole
/// numbers (so integers beyond 53 bits never round or collide), and Rust's shortest round-trip
/// `f64` string otherwise (so `8` and `8.0` both produce `"8"` and `-0.0` normalizes to `"0"`).
fn canonical_number(text: &str) -> Option<String> {
    if let Ok(whole) = text.parse::<i64>() {
        return Some(whole.to_string());
    }
    if let Ok(whole) = text.parse::<u64>() {
        return Some(whole.to_string());
    }
    let number = text.parse::<f64>().ok()?;
    Some(if number == 0.0 { 0.0 } else { number }.to_string())
}

/// Merges float counts whose JSON encodings represent the same number (such as `8` and `8.0`)
/// while preserving exact whole numbers and full IEEE 754 float precision.
fn merge_float_values(rows: Vec<FieldValueCount>) -> Vec<FieldValueCount> {
    let mut by_value: HashMap<String, i64> = HashMap::with_capacity(rows.len());
    let mut fallback = Vec::new();
    for row in rows {
        let Some(canonical) = canonical_number(&row.value) else {
            fallback.push(row);
            continue;
        };
        *by_value.entry(canonical).or_insert(0) += row.count;
    }
    let mut merged: Vec<FieldValueCount> = by_value
        .into_iter()
        .map(|(value, count)| FieldValueCount { value, count })
        .chain(fallback)
        .collect();
    merged.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.value.to_lowercase().cmp(&b.value.to_lowercase()))
            .then_with(|| a.value.cmp(&b.value))
    });
    merged
}
