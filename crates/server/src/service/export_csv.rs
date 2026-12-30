use std::collections::HashMap;
use std::io;

use csv::{Terminator, WriterBuilder};
use prince_inventory_core::{
    FieldKey, Item, LocationId, MAX_ARCHIVE_JSON_BYTES, MAX_LOCATION_DEPTH,
};
use serde_json::Value;
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::types::Json;
use tempfile::NamedTempFile;
use tokio_util::sync::CancellationToken;

use super::export::{Export, ExportFile, PAGE_ROWS, damaged, stored};
use super::items::item_from_row;
use super::{Service, ServiceResult};

/// Excel reads a file without it in the system's own character set.
const BYTE_ORDER_MARK: &str = "\u{feff}";
const OWN_COLUMNS: [&str; 10] = [
    "id",
    "name",
    "description",
    "quantity",
    "location",
    "tags",
    "archived",
    "created_at",
    "updated_at",
    "picture",
];
/// What a spreadsheet can take for the start of a formula, full-width forms included.
const FORMULA_STARTS: [char; 11] = [
    '\t', '\r', '\n', '=', '+', '-', '@', '\u{ff1d}', '\u{ff0b}', '\u{ff0d}', '\u{ff20}',
];

/// The tags are in the order of their names, as IDs: a page of items can share many long names.
const SELECT_ITEMS_WITH_TAGS: &str = "SELECT id, name, description, quantity, location_id, extra, \
    archived, picture, picture_attachment_id, NULL AS primary_image_id, created_at, updated_at, \
    (SELECT json_group_array(tags.id ORDER BY tags.name_key) \
    FROM item_tags JOIN tags ON tags.id = item_tags.tag_id WHERE item_id = items.id) AS tag_ids \
    FROM items WHERE id > ? ORDER BY id LIMIT ?";

impl Service {
    /// One row for each item of one snapshot as CSV, for a spreadsheet and not to restore from. It
    /// is written to a temporary file in the attachments directory. The work ends early if this
    /// future is dropped.
    ///
    /// Fails with [`ServiceError::DamagedData`](super::ServiceError::DamagedData) if a record
    /// cannot be read or the file would pass 256 MiB.
    pub async fn export_csv(&self) -> ServiceResult<Export> {
        Ok(self.export_csv_holding(()).await?.0)
    }

    /// As [`export_csv`](Self::export_csv), with `hold` as in
    /// [`export_archive_holding`](Self::export_archive_holding).
    pub(crate) async fn export_csv_holding<H: Send + 'static>(
        &self,
        hold: H,
    ) -> ServiceResult<(Export, H)> {
        self.export_file_holding(hold, |service, stop| async move {
            service.write_csv(MAX_ARCHIVE_JSON_BYTES, &stop).await
        })
        .await
    }

    async fn write_csv(
        &self,
        limit: u64,
        stop: &CancellationToken,
    ) -> ServiceResult<NamedTempFile> {
        // One snapshot for every read, so that what an item refers to is there.
        let mut tx = self.pool.begin().await?;
        let keys = item_field_keys(&mut tx).await?;
        let locations = Locations::read(&mut tx).await?;
        let tag_names = tag_names(&mut tx).await?;
        let mut file = ExportFile::new("the CSV file", self.blobs.temp_file()?, limit)?;
        file.buffer.extend_from_slice(BYTE_ORDER_MARK.as_bytes());
        let own = OWN_COLUMNS.map(str::to_owned);
        let custom = keys.iter().map(|key| format!("field.{}", key.as_str()));
        append_row(&mut file.buffer, own.into_iter().chain(custom))?;

        let mut after = i64::MIN;
        loop {
            let rows = sqlx::query(SELECT_ITEMS_WITH_TAGS)
                .bind(after)
                .bind(PAGE_ROWS)
                .fetch_all(&mut *tx)
                .await?;
            for row in &rows {
                after = row.try_get("id")?;
                let name = format!("item {after}");
                let (item, tag_ids) = stored(&name, item_with_tag_ids(row))?;
                let location = match item.location_id {
                    Some(id) => locations.path(id)?,
                    None => String::new(),
                };
                let tags: Vec<&str> = tag_ids
                    .iter()
                    .filter_map(|id| tag_names.get(id).map(String::as_str))
                    .collect();
                append_row(&mut file.buffer, cells(item, location, &tags, &keys))?;
                file.flush_if_full(stop).await?;
            }
            file.flush(stop).await?;
            if rows.is_empty() {
                return file.finish(stop).await;
            }
        }
    }
}

/// The keys of the item fields, in display order.
async fn item_field_keys(conn: &mut SqliteConnection) -> ServiceResult<Vec<FieldKey>> {
    let keys = sqlx::query_scalar::<_, String>(
        "SELECT key FROM extra_field_definitions WHERE entity_type = 'item' \
         ORDER BY sort_order, key",
    )
    .fetch_all(conn)
    .await;
    stored("item field", keys)?
        .iter()
        .map(|key| {
            FieldKey::parse(key)
                .map_err(|error| damaged(&format!("item field '{key}'"), &error.to_string()))
        })
        .collect()
}

fn item_with_tag_ids(row: &SqliteRow) -> Result<(Item, Vec<i64>), sqlx::Error> {
    Ok((item_from_row(row)?, row.try_get::<Json<_>, _>("tag_ids")?.0))
}

async fn tag_names(conn: &mut SqliteConnection) -> ServiceResult<HashMap<i64, String>> {
    let rows = sqlx::query("SELECT id, name FROM tags")
        .fetch_all(conn)
        .await?;
    rows.iter()
        .map(|row| {
            let id = row.try_get("id")?;
            Ok((id, stored(&format!("tag {id}"), row.try_get("name"))?))
        })
        .collect()
}

/// The name of every location, and the location it is in.
struct Locations(HashMap<i64, (String, Option<i64>)>);

impl Locations {
    async fn read(conn: &mut SqliteConnection) -> ServiceResult<Self> {
        let rows = sqlx::query("SELECT id, name, parent_id FROM locations")
            .fetch_all(conn)
            .await?;
        rows.iter()
            .map(|row| {
                let id: i64 = row.try_get("id")?;
                let name = stored(&format!("location {id}"), row.try_get("name"))?;
                Ok((id, (name, row.try_get("parent_id")?)))
            })
            .collect::<ServiceResult<_>>()
            .map(Self)
    }

    /// The names from the outermost location to this one, as `Home / Garage`.
    fn path(&self, id: LocationId) -> ServiceResult<String> {
        let refuse = |reason| damaged(&format!("location {}", id.0), reason);
        let mut names = Vec::new();
        let mut next = Some(id.0);
        while let Some(id) = next {
            if names.len() == MAX_LOCATION_DEPTH {
                return Err(refuse("it is too deep, or lies inside itself"));
            }
            let Some((name, parent)) = self.0.get(&id) else {
                return Err(refuse("it, or a location it is in, does not exist"));
            };
            names.push(name.as_str());
            next = *parent;
        }
        names.reverse();
        Ok(names.join(" / "))
    }
}

/// The cells of an item, in the order of [`OWN_COLUMNS`] and then of `keys`.
fn cells(item: Item, location: String, tags: &[&str], keys: &[FieldKey]) -> Vec<String> {
    let mut cells = vec![
        item.id.0.to_string(),
        text_cell(item.name),
        text_cell(item.description),
        item.quantity.get().to_string(),
        text_cell(location),
        text_cell(tags.join("; ")),
        item.archived.to_string(),
        text_cell(item.created_at),
        text_cell(item.updated_at),
        item.picture
            .map_or_else(String::new, |picture| text_cell(picture.into())),
    ];
    cells.extend(keys.iter().map(|key| match item.extra.get(key.as_str()) {
        Some(value) => value_cell(value),
        None => String::new(),
    }));
    cells
}

fn value_cell(value: &Value) -> String {
    match value {
        Value::Number(_) | Value::Bool(_) => value.to_string(),
        Value::Array(choices) => {
            let choices: Vec<String> = choices.iter().map(plain).collect();
            text_cell(choices.join("; "))
        }
        _ => text_cell(plain(value)),
    }
}

/// A string without quotes, or any other value as JSON.
fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}

/// `text`, with a `'` in front if a spreadsheet could run it as a formula.
fn text_cell(text: String) -> String {
    if text.starts_with(FORMULA_STARTS) {
        return format!("'{text}");
    }
    text
}

fn append_row(buffer: &mut Vec<u8>, cells: impl IntoIterator<Item = String>) -> io::Result<()> {
    let mut row = WriterBuilder::new()
        .terminator(Terminator::CRLF)
        .from_writer(buffer);
    row.write_record(cells)?;
    row.flush()
}

#[cfg(test)]
mod tests {
    use prince_inventory_core::ItemDraft;

    use super::*;
    use crate::db;

    #[tokio::test]
    async fn the_file_has_a_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool, dir.path().join("attachments")).unwrap();
        service.create_item(&ItemDraft::new("drill")).await.unwrap();
        let stop = CancellationToken::new();
        let written = service.write_csv(1024, &stop).await.unwrap();
        let size = written.as_file().metadata().unwrap().len();

        service.write_csv(size, &stop).await.unwrap();
        let refused = service.write_csv(size - 1, &stop).await.unwrap_err();

        assert_eq!(
            refused.to_string(),
            format!("the CSV file: it takes more than {} bytes", size - 1)
        );
    }

    #[test]
    fn a_text_that_could_be_a_formula_gets_an_apostrophe() {
        for text in [
            "=1+1", "+1", "-1", "@SUM(A1)", "\t=1", "\r=1", "\n=1", "＝1", "＋1", "－1", "＠A1",
        ] {
            assert_eq!(text_cell(text.to_owned()), format!("'{text}"));
        }
        for text in ["", "drill", "a=1", "3-pin", "'quoted"] {
            assert_eq!(text_cell(text.to_owned()), text);
        }
    }
}
