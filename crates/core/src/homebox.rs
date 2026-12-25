//! Reads the CSV file that Homebox exports. Its columns were read from the source of Homebox
//! 0.27.1; older names of a column are taken too.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use csv::{ByteRecord, ReaderBuilder};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    FieldKey, FieldPreset, FieldType, MAX_FIELD_VALUE_LEN, MAX_LOCATION_DEPTH, MAX_NAME_LEN,
    Quantity, tag_name_key, validate_description, validate_name,
};

/// The most rows a file can have, without its header.
pub const MAX_HOMEBOX_ROWS: usize = 10_000;
/// The most columns a file can have. Homebox has 25, and one more for each custom field.
const MAX_COLUMNS: usize = 200;
/// The most tags a row can have. Those of an item are in its record in an export, which has a limit
/// of its own.
const MAX_TAGS: usize = 1_000;
/// The most names of tags and locations a file can have, counted in each row. An import stores
/// them in one transaction, which nothing else can write beside.
const MAX_NAMES: usize = 100_000;
/// How many rows that do not fit are named.
const NAMED_MISFITS: usize = 20;
const CUSTOM_FIELD_PREFIX: &str = "HB.field.";
/// What Homebox puts a `'` in front of.
const FORMULA_STARTS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// What a Homebox file has. Names are trimmed and valid.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeboxFile {
    /// The columns that are values of fields. [`HomeboxItem::values`] refers to them by index.
    pub columns: Vec<HomeboxColumn>,
    /// The columns that are none of Homebox's.
    pub unknown_columns: Vec<String>,
    /// Outermost first.
    pub locations: Vec<HomeboxLocation>,
    pub items: Vec<HomeboxItem>,
    /// The rows that are in neither list.
    pub misfits: Misfits,
}

/// A column with the field it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeboxColumn {
    pub header: String,
    /// The key of the field, or `None` when it is found by its name.
    pub key: Option<&'static str>,
    pub name: String,
    pub field_type: FieldType,
}

impl HomeboxColumn {
    /// Whether Homebox writes this value also for an item that has none: a price of 0 or `false`.
    pub fn may_mean_none(&self, value: &str) -> bool {
        match self.field_type {
            FieldType::Boolean => value == "false",
            FieldType::Float => value.parse() == Ok(0.0),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeboxLocation {
    /// The names of the locations it is in, outermost first, and its own.
    pub path: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HomeboxItem {
    /// Where its row starts in the file, counted from 1.
    pub line: u64,
    pub name: String,
    pub description: String,
    pub quantity: Quantity,
    pub archived: bool,
    /// The names of the locations it is in, outermost first.
    pub path: Vec<String>,
    /// Distinct, ignoring case.
    pub tags: Vec<String>,
    /// What tells it from every other item of the Homebox, if the file says.
    pub reference: Option<String>,
    /// The index of a column and the text in it, for each one that is not empty. See
    /// [`HomeboxColumn::may_mean_none`].
    pub values: Vec<(usize, String)>,
}

/// What an import of a Homebox file did.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeboxImport {
    pub items_added: usize,
    /// Those whose reference an item had already
    pub items_skipped: usize,
    pub locations_added: usize,
    pub tags_added: usize,
    /// The keys of the item fields that were made
    pub fields_added: Vec<FieldKey>,
    /// The columns that are none of Homebox's, and those with values but no field for them
    pub columns_left_out: Vec<String>,
}

/// The rows that do not fit, by the line they start at, each with the first reason found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Misfits(BTreeMap<u64, String>);

impl Misfits {
    pub fn add(&mut self, line: u64, reason: impl Into<String>) {
        self.0.entry(line).or_insert_with(|| reason.into());
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for Misfits {
    /// Names the first rows, and says how many there are.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.0.len();
        write!(
            f,
            "{count} {} not fit",
            if count == 1 { "row does" } else { "rows do" }
        )?;
        if count > NAMED_MISFITS {
            write!(f, ", the first {NAMED_MISFITS} of them")?;
        }
        for (index, (line, reason)) in self.0.iter().take(NAMED_MISFITS).enumerate() {
            write!(
                f,
                "{} line {line}: {reason}",
                if index == 0 { ":" } else { ";" }
            )?;
        }
        Ok(())
    }
}

/// Why a file is not one of Homebox, or not one that can be read.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HomeboxFileError {
    #[error("the file has no column HB.name, so it is not an export of Homebox")]
    NotHomebox,
    #[error("the column {0} is there twice")]
    RepeatedColumn(String),
    #[error("the name of column {0} is empty, too long or not UTF-8")]
    InvalidColumn(usize),
    #[error("the file has more than {MAX_COLUMNS} columns")]
    TooManyColumns,
    #[error("the file has more than {MAX_HOMEBOX_ROWS} rows")]
    TooManyRows,
    #[error("the file has more than {MAX_NAMES} names of tags and locations in its rows")]
    TooManyNames,
}

impl HomeboxFile {
    /// Reads the whole file. A row that does not fit is among the
    /// [`misfits`](HomeboxFile::misfits), and does not keep the others from being read.
    pub fn read(content: &[u8]) -> Result<Self, HomeboxFileError> {
        let mut reader = ReaderBuilder::new()
            .has_headers(false)
            .flexible(true)
            .from_reader(content);
        let mut row = ByteRecord::new();
        // Reading from memory cannot fail, and rows of any length and any bytes are taken.
        let mut next = |row: &mut ByteRecord| reader.read_byte_record(row).unwrap_or(false);
        if !next(&mut row) {
            return Err(HomeboxFileError::NotHomebox);
        }
        let header = Header::read(&row)?;
        let mut rows = Rows::default();
        let mut count = 0;
        while next(&mut row) {
            count += 1;
            if count > MAX_HOMEBOX_ROWS {
                return Err(HomeboxFileError::TooManyRows);
            }
            let line = row.position().map_or(0, |start| line_of(content, start));
            if let Err(reason) = rows.add(&header, line, &row) {
                rows.misfits.add(line, reason);
            }
            if rows.names > MAX_NAMES {
                return Err(HomeboxFileError::TooManyNames);
            }
        }
        // Stable, so of two rows for one location the first counts.
        rows.locations.sort_by_key(|location| location.path.len());
        Ok(Self {
            columns: header.fields,
            unknown_columns: header.unknown,
            locations: rows.locations,
            items: rows.items,
            misfits: rows.misfits,
        })
    }
}

/// What a column is.
#[derive(Debug, Clone, Copy)]
enum Role {
    Name,
    Description,
    Quantity,
    Archived,
    Location,
    Tags,
    Url,
    ImportRef,
    /// The index of a [`HomeboxColumn`].
    Field(usize),
    Unknown,
}

struct Header {
    roles: Vec<Role>,
    fields: Vec<HomeboxColumn>,
    unknown: Vec<String>,
}

impl Header {
    fn read(row: &ByteRecord) -> Result<Self, HomeboxFileError> {
        if row.len() > MAX_COLUMNS {
            return Err(HomeboxFileError::TooManyColumns);
        }
        let mut header = Self {
            roles: Vec::new(),
            fields: Vec::new(),
            unknown: Vec::new(),
        };
        let mut seen = HashSet::new();
        for (index, name) in row.iter().enumerate() {
            let name = std::str::from_utf8(name)
                .ok()
                .filter(|name| !name.trim().is_empty())
                .filter(|name| name.chars().count() <= CUSTOM_FIELD_PREFIX.len() + MAX_NAME_LEN)
                .ok_or(HomeboxFileError::InvalidColumn(index + 1))?;
            if !seen.insert(name) {
                return Err(HomeboxFileError::RepeatedColumn(name.to_owned()));
            }
            let role = header.role(name, index)?;
            header.roles.push(role);
        }
        if !seen.contains("HB.name") {
            return Err(HomeboxFileError::NotHomebox);
        }
        Ok(header)
    }

    fn role(&mut self, header: &str, index: usize) -> Result<Role, HomeboxFileError> {
        Ok(match header {
            "HB.name" => Role::Name,
            "HB.description" => Role::Description,
            "HB.quantity" => Role::Quantity,
            "HB.archived" => Role::Archived,
            "HB.location" => Role::Location,
            "HB.tags" | "HB.labels" => Role::Tags,
            "HB.url" => Role::Url,
            "HB.import_ref" => Role::ImportRef,
            _ => {
                let (key, name, field_type) = if let Some(known) = known_field(header) {
                    known
                } else if let Some(name) = header.strip_prefix(CUSTOM_FIELD_PREFIX) {
                    let name = validate_name(name)
                        .map_err(|_| HomeboxFileError::InvalidColumn(index + 1))?;
                    (None, name, FieldType::Text)
                } else {
                    self.unknown.push(header.to_owned());
                    return Ok(Role::Unknown);
                };
                self.fields.push(HomeboxColumn {
                    header: header.to_owned(),
                    key,
                    name,
                    field_type,
                });
                Role::Field(self.fields.len() - 1)
            }
        })
    }
}

/// The key, name and type of the field that a column of Homebox's own is for.
fn known_field(header: &str) -> Option<(Option<&'static str>, String, FieldType)> {
    use FieldType::{Boolean, Date, Float, Text};
    let (key, name, field_type) = match header {
        "HB.purchase_date" | "HB.purchase_time" => return preset_field("purchase_date"),
        "HB.purchase_price" => return preset_field("purchase_price"),
        "HB.purchase_from" => return preset_field("vendor"),
        "HB.warranty_expires" => return preset_field("warranty_until"),
        "HB.manufacturer" => return preset_field("manufacturer"),
        "HB.model_number" => return preset_field("model"),
        "HB.serial_number" => return preset_field("serial_number"),
        "HB.warranty_details" => ("warranty_details", "Warranty details", Text),
        "HB.lifetime_warranty" => ("lifetime_warranty", "Lifetime warranty", Boolean),
        "HB.insured" => ("insured", "Insured", Boolean),
        "HB.sold_to" => ("sold_to", "Sold to", Text),
        "HB.sold_date" | "HB.sold_time" => ("sold_date", "Sold date", Date),
        "HB.sold_price" => ("sold_price", "Sold price", Float),
        "HB.sold_notes" => ("sold_notes", "Sold notes", Text),
        "HB.notes" => ("notes", "Notes", Text),
        "HB.asset_id" => ("asset_id", "Asset ID", Text),
        "HB.parent_import_ref" => ("parent_import_ref", "Parent import reference", Text),
        _ => return None,
    };
    Some((Some(key), name.to_owned(), field_type))
}

fn preset_field(key: &'static str) -> Option<(Option<&'static str>, String, FieldType)> {
    [FieldPreset::Purchases, FieldPreset::Hardware]
        .into_iter()
        .flat_map(FieldPreset::fields)
        .find(|definition| definition.key.as_str() == key)
        .map(|definition| {
            (
                Some(key),
                definition.field.name,
                definition.field.field_type,
            )
        })
}

#[derive(Default)]
struct Rows {
    locations: Vec<HomeboxLocation>,
    items: Vec<HomeboxItem>,
    misfits: Misfits,
    /// How many names of tags and locations there are so far.
    names: usize,
    /// The line of each reference.
    references: HashMap<String, u64>,
}

impl Rows {
    /// Fails with why the row does not fit.
    fn add(&mut self, header: &Header, line: u64, row: &ByteRecord) -> Result<(), String> {
        if row.len() != header.roles.len() {
            return Err(format!(
                "it has {} values for {} columns",
                row.len(),
                header.roles.len()
            ));
        }
        let mut item = HomeboxItem {
            line,
            name: String::new(),
            description: String::new(),
            quantity: Quantity::ONE,
            archived: false,
            path: Vec::new(),
            tags: Vec::new(),
            reference: None,
            values: Vec::new(),
        };
        let mut url = "";
        let mut import_ref = "";
        for (role, cell) in header.roles.iter().zip(row) {
            let text = std::str::from_utf8(cell).map_err(|_| "it is not UTF-8".to_owned())?;
            let text = without_protection(text);
            match *role {
                Role::Name => item.name = text.to_owned(),
                Role::Description => item.description = text.to_owned(),
                Role::Quantity => item.quantity = quantity(text)?,
                Role::Archived => item.archived = boolean(text, "HB.archived")?,
                Role::Location => item.path = names(text, '/', MAX_LOCATION_DEPTH)?,
                Role::Tags => item.tags.extend(names(text, ';', MAX_TAGS)?),
                Role::Url => url = text,
                Role::ImportRef => import_ref = text.trim(),
                Role::Field(index) => {
                    if let Some(value) = field_value(&header.fields[index], text)? {
                        item.values.push((index, value));
                    }
                }
                Role::Unknown => {}
            }
        }
        if item.tags.len() > MAX_TAGS {
            return Err(format!("it has more than {MAX_TAGS} tags"));
        }
        validate_description(&item.description).map_err(|error| error.to_string())?;
        let is_location = url
            .rsplit_once('/')
            .is_some_and(|(kind, id)| kind.ends_with("/location") && !id.trim().is_empty());
        if is_location {
            // Split as it is in the paths of the locations inside it.
            let own = names(&item.name, '/', MAX_LOCATION_DEPTH)?;
            if own.is_empty() {
                return Err("it is a location without a name".to_owned());
            }
            item.path.extend(own);
            check_depth(&item.path)?;
            self.names += item.path.len();
            self.locations.push(HomeboxLocation {
                path: item.path,
                description: item.description,
            });
            return Ok(());
        }
        item.name = validate_name(&item.name).map_err(|error| error.to_string())?;
        check_depth(&item.path)?;
        let mut seen = HashSet::new();
        item.tags.retain(|tag| seen.insert(tag_name_key(tag)));
        item.reference = self.reference(line, url, import_ref)?;
        self.names += item.path.len() + item.tags.len();
        self.items.push(item);
        Ok(())
    }

    fn reference(
        &mut self,
        line: u64,
        url: &str,
        import_ref: &str,
    ) -> Result<Option<String>, String> {
        let id = url.rsplit_once("/item/").map_or("", |(_, id)| id.trim());
        let reference = if id.is_empty() { import_ref } else { id };
        if reference.is_empty() {
            return Ok(None);
        }
        if reference.chars().count() > MAX_FIELD_VALUE_LEN {
            return Err("its reference is too long".to_owned());
        }
        if let Some(first) = self.references.get(reference) {
            return Err(format!("it has the same reference as line {first}"));
        }
        self.references.insert(reference.to_owned(), line);
        Ok(Some(reference.to_owned()))
    }
}

/// The line that a row starts on. `start` is where the reader stopped after the row before, which
/// can be ahead of the rest of a line ending or of blank lines.
fn line_of(content: &[u8], start: &csv::Position) -> u64 {
    let rest = usize::try_from(start.byte()).map_or(&[][..], |byte| &content[byte..]);
    let line_ends = rest.iter().take_while(|byte| matches!(byte, b'\r' | b'\n'));
    start.line() + line_ends.filter(|byte| **byte == b'\n').count() as u64
}

/// `text` without the `'` that Homebox puts in front of what a spreadsheet could run, and of what
/// already looks as if it had one.
fn without_protection(text: &str) -> &str {
    match text.strip_prefix('\'') {
        Some(rest) if rest.trim_start_matches('\'').starts_with(FORMULA_STARTS) => rest,
        _ => text,
    }
}

/// The names in a list, without empty ones. Of a list with more than `most`, it reads only one
/// more.
fn names(list: &str, separator: char, most: usize) -> Result<Vec<String>, String> {
    list.split(separator)
        .filter(|name| !name.trim().is_empty())
        .take(most + 1)
        .map(|name| validate_name(name).map_err(|error| error.to_string()))
        .collect()
}

fn check_depth(path: &[String]) -> Result<(), String> {
    if path.len() > MAX_LOCATION_DEPTH {
        return Err(format!(
            "its location is more than {MAX_LOCATION_DEPTH} levels deep"
        ));
    }
    Ok(())
}

/// One, when the cell is empty.
fn quantity(text: &str) -> Result<Quantity, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Quantity::ONE);
    }
    // Homebox has fractions and writes none for a whole number.
    text.parse()
        .ok()
        .and_then(|count| Quantity::new(count).ok())
        .ok_or_else(|| "HB.quantity must be a whole number that is not negative".to_owned())
}

/// `false`, when the cell is empty. Takes the forms that Homebox documents.
fn boolean(text: &str, column: &str) -> Result<bool, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "t" | "yes" | "1" => Ok(true),
        "" | "false" | "f" | "no" | "0" => Ok(false),
        _ => Err(format!("{column} must be true or false")),
    }
}

/// The text of a value, or `None` when the cell is empty.
fn field_value(column: &HomeboxColumn, text: &str) -> Result<Option<String>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    Ok(match column.field_type {
        FieldType::Boolean => Some(boolean(text, &column.header)?.to_string()),
        FieldType::Float | FieldType::Date => Some(text.trim().to_owned()),
        _ => Some(text.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_DESCRIPTION_LEN;

    const ITEM: &str = "https://box.example/item/";
    const LOCATION: &str = "https://box.example/location/";

    fn read(csv: &str) -> HomeboxFile {
        HomeboxFile::read(csv.as_bytes()).unwrap()
    }

    /// The file of these columns with one row.
    fn one(header: &str, row: &str) -> HomeboxFile {
        read(&format!("HB.name,{header}\nsaw,{row}\n"))
    }

    fn only_item(file: &HomeboxFile) -> &HomeboxItem {
        assert!(file.misfits.is_empty(), "{}", file.misfits);
        assert_eq!(file.items.len(), 1);
        &file.items[0]
    }

    #[test]
    fn a_row_is_an_item_with_its_values() {
        let file = read(&format!(
            "\u{feff}HB.purchase_date,HB.import_ref,HB.url,HB.name,HB.description,HB.location,\
             HB.tags,HB.quantity,HB.purchase_price,HB.archived,HB.insured,HB.field.Blade size\r\n\
             2026-01-31,ref-1,{ITEM}ab-1, saw ,\"two\r\nlines\",Home / Garage,power; Power ;loud,\
             3,99.5,true,true,190 mm\r\n"
        ));

        let item = only_item(&file);

        let expected = HomeboxItem {
            line: 2,
            name: "saw".to_owned(),
            description: "two\r\nlines".to_owned(),
            quantity: Quantity::new(3).unwrap(),
            archived: true,
            path: vec!["Home".to_owned(), "Garage".to_owned()],
            tags: vec!["power".to_owned(), "loud".to_owned()],
            reference: Some("ab-1".to_owned()),
            values: [(0, "2026-01-31"), (1, "99.5"), (2, "true"), (3, "190 mm")]
                .map(|(column, text)| (column, text.to_owned()))
                .to_vec(),
        };
        assert_eq!(*item, expected);
        let columns: Vec<_> = file
            .columns
            .iter()
            .map(|column| (column.key, column.name.as_str(), column.field_type))
            .collect();
        assert_eq!(
            columns,
            [
                (Some("purchase_date"), "Purchase date", FieldType::Date),
                (Some("purchase_price"), "Purchase price", FieldType::Float),
                (Some("insured"), "Insured", FieldType::Boolean),
                (None, "Blade size", FieldType::Text),
            ]
        );
    }

    #[test]
    fn what_homebox_writes_for_no_value_may_mean_none() {
        let header = "HB.quantity,HB.archived,HB.location,HB.tags,HB.url,HB.import_ref,\
                      HB.purchase_price,HB.sold_price,HB.insured,HB.lifetime_warranty,\
                      HB.sold_date,HB.notes,HB.field.Size";

        let file = one(header, ",,,,,,0,0.00,false,false,, ,");

        let item = only_item(&file);
        assert_eq!(item.quantity, Quantity::ONE);
        assert!(!item.archived);
        assert_eq!((item.path.len(), item.tags.len()), (0, 0));
        assert_eq!(item.reference, None);
        let values: Vec<_> = item.values.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(values, ["0", "0.00", "false", "false"]);
        for (column, text) in &item.values {
            assert!(file.columns[*column].may_mean_none(text), "{text}");
        }
    }

    #[test]
    fn a_zero_or_false_in_a_custom_field_is_a_value() {
        let file = one("HB.field.A,HB.field.B", "0,false");

        let values = [(0, "0".to_owned()), (1, "false".to_owned())];
        assert_eq!(only_item(&file).values, values);
        assert!(!file.columns[0].may_mean_none("0"));
        assert!(!file.columns[1].may_mean_none("false"));
    }

    #[test]
    fn each_way_to_write_true_or_false_is_read() {
        for (texts, archived) in [
            (["true", "T", "Yes", "1"], true),
            (["false", "F", "no", "0"], false),
        ] {
            for text in texts {
                assert_eq!(
                    only_item(&one("HB.archived", text)).archived,
                    archived,
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn every_column_of_homebox_is_known() {
        use FieldType::{Boolean, Date, Float, Text};

        let header = "HB.purchase_date,HB.warranty_expires,HB.sold_date,HB.import_ref,\
                      HB.parent_import_ref,HB.url,HB.description,HB.notes,HB.purchase_from,\
                      HB.manufacturer,HB.model_number,HB.serial_number,HB.warranty_details,\
                      HB.sold_to,HB.sold_notes,HB.location,HB.tags,HB.asset_id,HB.quantity,\
                      HB.purchase_price,HB.sold_price,HB.archived,HB.insured,\
                      HB.lifetime_warranty,Mine,HB.new";

        let file = read(&format!("HB.name,{header}\n"));

        assert_eq!(file.unknown_columns, ["Mine", "HB.new"]);
        let fields: Vec<_> = file
            .columns
            .iter()
            .map(|column| {
                (
                    column.header.as_str(),
                    column.key.unwrap(),
                    column.field_type,
                )
            })
            .collect();
        let expected = [
            ("HB.purchase_date", "purchase_date", Date),
            ("HB.warranty_expires", "warranty_until", Date),
            ("HB.sold_date", "sold_date", Date),
            ("HB.parent_import_ref", "parent_import_ref", Text),
            ("HB.notes", "notes", Text),
            ("HB.purchase_from", "vendor", Text),
            ("HB.manufacturer", "manufacturer", Text),
            ("HB.model_number", "model", Text),
            ("HB.serial_number", "serial_number", Text),
            ("HB.warranty_details", "warranty_details", Text),
            ("HB.sold_to", "sold_to", Text),
            ("HB.sold_notes", "sold_notes", Text),
            ("HB.asset_id", "asset_id", Text),
            ("HB.purchase_price", "purchase_price", Float),
            ("HB.sold_price", "sold_price", Float),
            ("HB.insured", "insured", Boolean),
            ("HB.lifetime_warranty", "lifetime_warranty", Boolean),
        ];
        assert_eq!(fields, expected);
    }

    #[test]
    fn older_names_of_columns_are_taken() {
        let file = one(
            "HB.labels,HB.purchase_time,HB.sold_time",
            "power,2026-01-31,2026-02-01",
        );

        assert_eq!(only_item(&file).tags, ["power"]);
        let keys: Vec<_> = file.columns.iter().map(|column| column.key).collect();
        assert_eq!(keys, [Some("purchase_date"), Some("sold_date")]);
    }

    #[test]
    fn the_apostrophe_of_homebox_is_taken_off_and_any_other_stays() {
        for (cell, text) in [
            ("'=1", "=1"),
            ("'-5", "-5"),
            ("'+5", "+5"),
            ("'@a", "@a"),
            ("'\tb", "\tb"),
            ("''=1", "'=1"),
            ("'n' roll", "'n' roll"),
            ("'", "'"),
            ("=1", "=1"),
        ] {
            let file = one("HB.description,HB.field.A", &format!("{cell},{cell}"));

            let item = only_item(&file);
            assert_eq!(item.description, text);
            assert_eq!(item.values, [(0, text.to_owned())]);
        }
    }

    #[test]
    fn the_reference_is_the_id_in_the_url_or_else_the_import_reference() {
        for (url, import_ref, reference) in [
            ("https://box.example/item/ab-1", "r", Some("ab-1")),
            ("/item/ab-1", "", Some("ab-1")),
            ("https://box.example/item/", " r ", Some("r")),
            ("https://box.example/location/", "r", Some("r")),
            ("https://example.com/", "r", Some("r")),
            ("", "", None),
        ] {
            let file = one("HB.url,HB.import_ref", &format!("{url},{import_ref}"));

            assert_eq!(only_item(&file).reference.as_deref(), reference, "{url}");
        }
    }

    #[test]
    fn rows_that_are_locations_come_outermost_first_with_their_paths() {
        let file = read(&format!(
            "HB.name,HB.location,HB.url,HB.description\n\
             Shelf,Home / Garage,{LOCATION}3,top\n\
             saw,Home / Garage,https://box.example/location/item/4,\n\
             Garage,Home,{LOCATION}2,\n\
             A/B,,{LOCATION}5,\n\
             Home,,{LOCATION}1,mine\n"
        ));

        assert!(file.misfits.is_empty());
        assert_eq!(file.items.len(), 1);
        let locations: Vec<_> = file
            .locations
            .iter()
            .map(|location| (location.path.join(">"), location.description.as_str()))
            .collect();
        let expected = [
            ("Home", "mine"),
            ("Home>Garage", ""),
            ("A>B", ""),
            ("Home>Garage>Shelf", "top"),
        ];
        assert_eq!(
            locations,
            expected.map(|(path, description)| (path.to_owned(), description))
        );
    }

    #[test]
    fn a_row_that_does_not_fit_is_named_by_its_line() {
        let deep = vec!["a"; MAX_LOCATION_DEPTH + 1].join("/");
        let long = "a".repeat(MAX_NAME_LEN + 1);
        let tags = "a;".repeat(MAX_TAGS + 1);
        for (row, reason) in [
            ("saw,1", "it has 2 values for 7 columns"),
            (" ,1,,,,,", "name"),
            ("saw,1.5,,,,,", "HB.quantity"),
            ("saw,-1,,,,,", "HB.quantity"),
            ("saw,1,maybe,,,,", "HB.archived"),
            ("saw,1,,perhaps,,,", "HB.insured"),
            (&format!("saw,1,,,{deep},,"), "32 levels"),
            (&format!("{deep},1,,,,x/location/1,"), "32 levels"),
            (&format!("saw,1,,,{long},,"), "256"),
            (",1,,,,x/location/1,", "without a name"),
            ("/,1,,,Home,x/location/1,", "without a name"),
            (
                &format!("saw,1,,,,/item/{},", "a".repeat(MAX_FIELD_VALUE_LEN + 1)),
                "its reference is too long",
            ),
            (&format!("saw,1,,,,,{tags}"), "more than 1000 tags"),
        ] {
            let file = read(&format!(
                "HB.name,HB.quantity,HB.archived,HB.insured,HB.location,HB.url,HB.tags\n\
                 \"two\nlines\",1,,,,,\n{row}\n"
            ));

            assert_eq!(file.items.len(), 1, "{row}");
            let misfits = file.misfits.to_string();
            assert!(
                misfits.starts_with("1 row does not fit: line 4: "),
                "{misfits}"
            );
            assert!(misfits.contains(reason), "{misfits}");
        }
    }

    #[test]
    fn a_description_that_is_too_long_does_not_fit() {
        let file = one("HB.description", &"a".repeat(MAX_DESCRIPTION_LEN + 1));

        assert!(!file.misfits.is_empty());
        assert_eq!(file.items, []);
    }

    #[test]
    fn a_row_has_its_line_whatever_ends_the_lines() {
        for csv in [
            "HB.name\nsaw\n\n\ndrill\n",
            "HB.name\r\nsaw\r\n\r\n\r\ndrill\r\n",
            "\u{feff}HB.name\nsaw\n\n\ndrill",
        ] {
            let lines: Vec<u64> = read(csv).items.iter().map(|item| item.line).collect();
            assert_eq!(lines, [2, 5], "{csv:?}");
        }
    }

    #[test]
    fn a_row_that_is_not_utf_8_does_not_fit() {
        let file = HomeboxFile::read(b"HB.name\nsaw\n\xff\n").unwrap();

        let misfits = file.misfits.to_string();
        assert_eq!(misfits, "1 row does not fit: line 3: it is not UTF-8");
    }

    #[test]
    fn a_reference_used_twice_does_not_fit() {
        let file = read("HB.name,HB.import_ref\na,1\nb,2\nc,1\n");

        assert_eq!(
            file.misfits.to_string(),
            "1 row does not fit: line 4: it has the same reference as line 2"
        );
    }

    #[test]
    fn only_the_first_rows_that_do_not_fit_are_named() {
        let mut misfits = Misfits::default();
        for line in (2..=22).rev() {
            misfits.add(line, "no");
        }
        misfits.add(2, "another reason");

        let text = misfits.to_string();

        assert!(text.starts_with("21 rows do not fit, the first 20 of them: line 2: no; line 3:"));
        assert!(text.ends_with("; line 21: no"), "{text}");
    }

    #[test]
    fn what_is_no_homebox_file_is_refused() {
        let long = format!("HB.name,{}", "a".repeat(300));
        let many = format!("HB.name{}", ",".repeat(MAX_COLUMNS));
        for (csv, error) in [
            ("", HomeboxFileError::NotHomebox),
            ("name,quantity\nsaw,1\n", HomeboxFileError::NotHomebox),
            (
                "HB.name,HB.url,HB.url\n",
                HomeboxFileError::RepeatedColumn("HB.url".to_owned()),
            ),
            ("HB.name,HB.field. \n", HomeboxFileError::InvalidColumn(2)),
            ("HB.name, \n", HomeboxFileError::InvalidColumn(2)),
            (&long, HomeboxFileError::InvalidColumn(2)),
            (&many, HomeboxFileError::TooManyColumns),
        ] {
            assert_eq!(HomeboxFile::read(csv.as_bytes()), Err(error));
        }
        assert_eq!(
            HomeboxFile::read(b"HB.name,\xff\n"),
            Err(HomeboxFileError::InvalidColumn(2))
        );
    }

    #[test]
    fn a_file_has_a_limit_of_rows() {
        let most = format!("HB.name\n{}", "saw\n".repeat(MAX_HOMEBOX_ROWS));

        assert_eq!(read(&most).items.len(), MAX_HOMEBOX_ROWS);
        assert_eq!(
            HomeboxFile::read(format!("{most}saw\n").as_bytes()),
            Err(HomeboxFileError::TooManyRows)
        );
    }

    #[test]
    fn a_file_has_a_limit_of_names() {
        let tags: Vec<_> = (0..MAX_TAGS).map(|tag| tag.to_string()).collect();
        let item = format!("saw,{},,\n", tags.join(";"));
        // Those in the name of a location count as well.
        let location = format!("{0},,{0},/location/1\n", "a/".repeat(10));
        let most = format!(
            "HB.name,HB.tags,HB.location,HB.url\n{}{}",
            item.repeat(MAX_NAMES / MAX_TAGS - 1),
            location.repeat(MAX_TAGS / 20)
        );

        let file = read(&most);

        assert!(file.misfits.is_empty(), "{}", file.misfits);
        for more in ["saw,a,,\n", "saw,,a,\n", "a,,,/location/1\n"] {
            assert_eq!(
                HomeboxFile::read(format!("{most}{more}").as_bytes()).err(),
                Some(HomeboxFileError::TooManyNames),
                "{more}"
            );
        }
    }
}
