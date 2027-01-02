use std::collections::{HashMap, HashSet};

use prince_inventory_core::{
    EntityType, FieldDefinition, FieldDraft, FieldKey, FieldType, HomeboxColumn, HomeboxFile,
    HomeboxImport, HomeboxItem, HomeboxLocation, MAX_FIELD_KEY_LEN, MAX_FIELDS_PER_ENTITY,
    ValidationError, tag_name_key,
};
use serde_json::{Map, Value};
use sqlx::Row;
use sqlx::sqlite::SqliteConnection;
use sqlx::types::Json;

use super::attachments::run_to_completion;
use super::fields::{complete_extra, fetch_fields, insert_field, json_path};
use super::{Service, ServiceError, ServiceResult};
use crate::token::new_label_code;

/// The key of the text field that tells which row of a Homebox an item was.
const REFERENCE_KEY: &str = "homebox_ref";
/// The most bytes the field values of all new items can take as JSON, and those of all new
/// locations. A default is repeated in each record, so a small file could store any amount.
const MAX_EXTRA_BYTES_ADDED: usize = 32 * 1024 * 1024;

impl Service {
    /// Adds the items of a Homebox file, with the locations, tags and fields they need and the
    /// file's own locations: all of it or, on any failure, nothing. An item whose reference an
    /// item here has already is skipped, whatever has changed in either.
    ///
    /// Without `create_fields`, values without a field are left out, and the answer names their
    /// columns. The field of the references is made in any case, once an added item has one.
    pub async fn import_homebox(
        &self,
        file: HomeboxFile,
        create_fields: bool,
    ) -> ServiceResult<HomeboxImport> {
        self.import_homebox_holding(file, create_fields, ()).await
    }

    /// As [`import_homebox`](Self::import_homebox), keeping `hold` until the work is done, which
    /// goes on when this future is dropped.
    pub(crate) async fn import_homebox_holding(
        &self,
        file: HomeboxFile,
        create_fields: bool,
        hold: impl Send + 'static,
    ) -> ServiceResult<HomeboxImport> {
        let service = self.clone();
        run_to_completion(async move {
            let _hold = hold;
            service.store_homebox(file, create_fields).await
        })
        .await
    }

    async fn store_homebox(
        &self,
        file: HomeboxFile,
        create_fields: bool,
    ) -> ServiceResult<HomeboxImport> {
        let mut tx = self.begin_write().await?;
        let reference_key = FieldKey::parse(REFERENCE_KEY)?;
        let known = known_references(&mut tx, &reference_key).await?;
        let is_known =
            |item: &HomeboxItem| item.reference.as_ref().is_some_and(|r| known.contains(r));
        let (skipped, items): (Vec<_>, Vec<_>) = file.items.into_iter().partition(is_known);

        let mut fields = Fields::new(fetch_fields(&mut tx, EntityType::Item).await?);
        let (targets, unmatched) = fields.for_columns(&file.columns, &items, create_fields)?;
        let reference = items
            .iter()
            .any(|item| item.reference.is_some())
            .then(|| fields.for_references(reference_key))
            .transpose()?;
        let mut misfits = file.misfits;
        let mut records = Vec::with_capacity(items.len());
        let mut extra_bytes = 0;
        for item in items {
            match fields.extra(&item, &file.columns, &targets, reference) {
                Ok(extra) => {
                    let extra = Value::Object(extra).to_string();
                    extra_bytes += extra.len();
                    check_extra_bytes(extra_bytes)?;
                    records.push((item, extra));
                }
                Err(reason) => misfits.add(item.line, reason),
            }
        }
        if !misfits.is_empty() {
            return Err(ServiceError::InvalidHomeboxFile(misfits.to_string()));
        }

        // Until the commit, since the tags of an item are stored before it.
        sqlx::query("PRAGMA defer_foreign_keys = ON")
            .execute(&mut *tx)
            .await?;
        for field in fields.added() {
            insert_field(&mut tx, field.entity_type, &field.key, &field.field).await?;
        }
        let mut locations = Locations::read(&mut tx).await?;
        for HomeboxLocation { path, description } in &file.locations {
            locations.find_or_add(&mut tx, path, description).await?;
        }
        let mut tags = Tags::read(&mut tx).await?;
        let mut id = last_item_id(&mut tx).await?;
        for (item, extra) in &records {
            id = id.saturating_add(1);
            let location = locations.find_or_add(&mut tx, &item.path, "").await?;
            let tag_ids = tags.find_or_add(&mut tx, &item.tags).await?;
            insert_item(&mut tx, id, item, extra, location, &tag_ids).await?;
        }
        tx.commit().await?;

        let mut columns_left_out = file.unknown_columns;
        columns_left_out.extend(unmatched);
        Ok(HomeboxImport {
            items_added: records.len(),
            items_skipped: skipped.len(),
            locations_added: locations.added,
            tags_added: tags.added,
            fields_added: fields
                .added()
                .iter()
                .map(|field| field.key.clone())
                .collect(),
            columns_left_out,
        })
    }
}

fn check_extra_bytes(total: usize) -> ServiceResult<()> {
    if total > MAX_EXTRA_BYTES_ADDED {
        return Err(ServiceError::InvalidHomeboxFile(format!(
            "the field values of its items or locations, defaults included, take more than {} MiB",
            MAX_EXTRA_BYTES_ADDED / 1024 / 1024
        )));
    }
    Ok(())
}

/// The references that items here have.
async fn known_references(
    conn: &mut SqliteConnection,
    key: &FieldKey,
) -> ServiceResult<HashSet<String>> {
    let references: Vec<String> =
        sqlx::query_scalar("SELECT extra ->> ?1 FROM items WHERE json_type(extra, ?1) = 'text'")
            .bind(json_path(key))
            .fetch_all(conn)
            .await?;
    Ok(references.into_iter().collect())
}

/// The item fields, with those that the import adds at the end.
struct Fields {
    definitions: Vec<FieldDefinition>,
    stored: usize,
}

impl Fields {
    fn new(definitions: Vec<FieldDefinition>) -> Self {
        Self {
            stored: definitions.len(),
            definitions,
        }
    }

    fn added(&self) -> &[FieldDefinition] {
        &self.definitions[self.stored..]
    }

    /// The index of the field for each column, and the names of the columns without one. A column
    /// that none of the items has a value for needs none.
    fn for_columns(
        &mut self,
        columns: &[HomeboxColumn],
        items: &[HomeboxItem],
        create: bool,
    ) -> ServiceResult<(Vec<Option<usize>>, Vec<String>)> {
        let used: HashSet<usize> = items
            .iter()
            .flat_map(|item| &item.values)
            .filter(|(column, text)| !columns[*column].may_mean_none(text))
            .map(|(column, _)| *column)
            .collect();
        let mut targets = vec![None; columns.len()];
        let mut unmatched = Vec::new();
        // Homebox's own columns first, since a new field for one has the type that fits it.
        let (own, custom): (Vec<_>, Vec<_>) = columns
            .iter()
            .enumerate()
            .partition(|(_, column)| column.key.is_some());
        for (index, column) in own.into_iter().chain(custom) {
            targets[index] = match self.find(column) {
                Some(field) => Some(field),
                None if !used.contains(&index) => None,
                None if create => {
                    let key = match column.key {
                        Some(key) => FieldKey::parse(key)?,
                        None => self.free_key(&column.name)?,
                    };
                    Some(self.add(key, FieldDraft::new(&column.name, column.field_type))?)
                }
                None => {
                    unmatched.push(column.header.clone());
                    None
                }
            };
        }
        Ok((targets, unmatched))
    }

    fn find(&self, column: &HomeboxColumn) -> Option<usize> {
        self.definitions.iter().position(|field| match column.key {
            Some(key) => field.key.as_str() == key,
            None => field.field.name == column.name,
        })
    }

    fn for_references(&mut self, key: FieldKey) -> ServiceResult<usize> {
        let found = self.definitions.iter().position(|field| field.key == key);
        match found {
            Some(index) if self.definitions[index].field.field_type == FieldType::Text => Ok(index),
            Some(_) => Err(ServiceError::InvalidHomeboxFile(format!(
                "the item field '{REFERENCE_KEY}' must be a text field, to hold the references of \
                 the file"
            ))),
            None => self.add(key, FieldDraft::new("Homebox reference", FieldType::Text)),
        }
    }

    /// Adds the field after the others.
    fn add(&mut self, key: FieldKey, mut field: FieldDraft) -> ServiceResult<usize> {
        if self.definitions.len() >= MAX_FIELDS_PER_ENTITY {
            return Err(ValidationError::TooManyFields.into());
        }
        let last = self.definitions.iter().map(|other| other.field.sort_order);
        field.sort_order = last.max().map_or(0, |last| last.saturating_add(1));
        self.definitions.push(FieldDefinition {
            entity_type: EntityType::Item,
            key,
            field,
        });
        Ok(self.definitions.len() - 1)
    }

    /// `name` as a key that no field has, with a number at the end if need be.
    fn free_key(&self, name: &str) -> ServiceResult<FieldKey> {
        let base: String = name
            .to_lowercase()
            .chars()
            .map(|c| match c {
                'a'..='z' | '0'..='9' => c,
                _ => '_',
            })
            .collect();
        let base = match base.trim_matches('_') {
            "" => "field",
            base => base,
        };
        let is_free = |key: &String| {
            let taken = |field: &FieldDefinition| field.key.as_str() == key;
            // Kept for the references, whose column comes after the others.
            key != REFERENCE_KEY && !self.definitions.iter().any(taken)
        };
        let shortened = |suffix: &str| {
            let length = base.len().min(MAX_FIELD_KEY_LEN - suffix.len());
            format!("{}{suffix}", &base[..length])
        };
        let key = std::iter::once(shortened(""))
            .chain((2..).map(|number: usize| shortened(&format!("_{number}"))))
            .find(is_free)
            .unwrap_or_default();
        Ok(FieldKey::parse(&key)?)
    }

    /// The custom field values of an item, or why its row does not fit.
    fn extra(
        &self,
        item: &HomeboxItem,
        columns: &[HomeboxColumn],
        targets: &[Option<usize>],
        reference: Option<usize>,
    ) -> Result<Map<String, Value>, String> {
        let mut extra = Map::new();
        let values = item.values.iter().filter_map(|(column, text)| {
            let target = targets[*column]?;
            // Left out, it would become the default.
            let has_default = self.definitions[target].field.default_value.is_some();
            (has_default || !columns[*column].may_mean_none(text)).then_some((target, text))
        });
        for (target, text) in values.chain(reference.zip(item.reference.as_ref())) {
            let FieldDefinition { key, field, .. } = &self.definitions[target];
            let value = match field.field_type {
                FieldType::Text => Value::String(text.clone()),
                other => other.read_value(text.trim()),
            };
            let value = if field.multi_choice {
                Value::Array(vec![value])
            } else {
                value
            };
            if extra.insert(key.as_str().to_owned(), value).is_some() {
                return Err(format!(
                    "two columns have a value for field '{}'",
                    key.as_str()
                ));
            }
        }
        complete_extra(&self.definitions, extra).map_err(|error| error.to_string())
    }
}

/// The IDs of locations by the one they are in and their name.
struct Locations {
    ids: HashMap<(Option<i64>, String), i64>,
    /// What a new location gets for the fields with a default, as JSON.
    extra: String,
    added: usize,
}

impl Locations {
    async fn read(conn: &mut SqliteConnection) -> ServiceResult<Self> {
        let fields = fetch_fields(conn, EntityType::Location).await?;
        // The highest ID first, so that the lowest stays of several in the same place.
        let rows = sqlx::query("SELECT id, name, parent_id FROM locations ORDER BY id DESC")
            .fetch_all(conn)
            .await?;
        let ids = rows
            .iter()
            .map(|row| {
                let place = (row.try_get("parent_id")?, row.try_get("name")?);
                Ok((place, row.try_get("id")?))
            })
            .collect::<Result<_, sqlx::Error>>()?;
        Ok(Self {
            ids,
            extra: Value::Object(complete_extra(&fields, Map::new())?).to_string(),
            added: 0,
        })
    }

    /// The innermost location of the path. Those that are missing are added, the innermost with
    /// this description.
    async fn find_or_add(
        &mut self,
        conn: &mut SqliteConnection,
        path: &[String],
        description: &str,
    ) -> ServiceResult<Option<i64>> {
        let mut parent = None;
        for (index, name) in path.iter().enumerate() {
            let place = (parent, name.clone());
            let id = match self.ids.get(&place) {
                Some(id) => *id,
                None => {
                    check_extra_bytes((self.added + 1) * self.extra.len())?;
                    let is_innermost = index + 1 == path.len();
                    let id = sqlx::query(
                        "INSERT INTO locations (name, parent_id, description, extra) \
                         VALUES (?, ?, ?, ?)",
                    )
                    .bind(name)
                    .bind(parent)
                    .bind(if is_innermost { description } else { "" })
                    .bind(&self.extra)
                    .execute(&mut *conn)
                    .await?
                    .last_insert_rowid();
                    self.added += 1;
                    self.ids.insert(place, id);
                    id
                }
            };
            parent = Some(id);
        }
        Ok(parent)
    }
}

/// The IDs of tags by their name, ignoring case.
struct Tags {
    ids: HashMap<String, i64>,
    added: usize,
}

impl Tags {
    async fn read(conn: &mut SqliteConnection) -> ServiceResult<Self> {
        let rows = sqlx::query("SELECT id, name_key FROM tags")
            .fetch_all(conn)
            .await?;
        let ids = rows
            .iter()
            .map(|row| Ok((row.try_get("name_key")?, row.try_get("id")?)))
            .collect::<Result<_, sqlx::Error>>()?;
        Ok(Self { ids, added: 0 })
    }

    async fn find_or_add(
        &mut self,
        conn: &mut SqliteConnection,
        names: &[String],
    ) -> ServiceResult<Vec<i64>> {
        let mut found = Vec::with_capacity(names.len());
        for name in names {
            let key = tag_name_key(name);
            let id = match self.ids.get(&key) {
                Some(id) => *id,
                None => {
                    let id = sqlx::query("INSERT INTO tags (name, name_key) VALUES (?, ?)")
                        .bind(name)
                        .bind(&key)
                        .execute(&mut *conn)
                        .await?
                        .last_insert_rowid();
                    self.added += 1;
                    self.ids.insert(key, id);
                    id
                }
            };
            found.push(id);
        }
        Ok(found)
    }
}

/// The last ID given to an item, or 0.
async fn last_item_id(conn: &mut SqliteConnection) -> ServiceResult<i64> {
    let last = sqlx::query_scalar("SELECT seq FROM sqlite_sequence WHERE name = 'items'")
        .fetch_optional(conn)
        .await?;
    Ok(last.unwrap_or(0))
}

async fn insert_item(
    conn: &mut SqliteConnection,
    id: i64,
    item: &HomeboxItem,
    extra: &str,
    location: Option<i64>,
    tag_ids: &[i64],
) -> ServiceResult<()> {
    // Before the item, which is then indexed for search once, and not again for each tag.
    sqlx::query("INSERT INTO item_tags (item_id, tag_id) SELECT ?, value FROM json_each(?)")
        .bind(id)
        .bind(Json(tag_ids))
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO items (id, code, name, description, quantity, location_id, extra, archived) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(new_label_code()?.as_str())
    .bind(&item.name)
    .bind(&item.description)
    .bind(item.quantity.get())
    .bind(location)
    .bind(extra)
    .bind(item.archived)
    .execute(conn)
    .await?;
    Ok(())
}
