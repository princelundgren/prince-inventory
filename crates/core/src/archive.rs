//! The `inventory.json` of an archive: an object with `format`, `version`, `last_ids`, `fields`,
//! `locations`, `tags`, `items` and `attachments`, in that order, so that it can be written and
//! read one record at a time.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::{
    EntityType, FieldDefinition, Location, MAX_FIELDS_PER_ENTITY, MAX_LOCATION_DEPTH,
    ValidationError, check_extra, check_extra_size, validate_description, validate_name,
};

/// The `format` of `inventory.json`.
pub const ARCHIVE_FORMAT: &str = "prince-inventory";
/// The `version` of `inventory.json`.
pub const ARCHIVE_VERSION: u32 = 1;
/// The highest ID a record of an archive can have, which every JSON reader takes exactly.
const MAX_ARCHIVE_ID: i64 = (1 << 53) - 1;

/// The last ID given out for each kind of record, 0 when none was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastIds {
    pub item: i64,
    pub location: i64,
    pub tag: i64,
    pub attachment: i64,
}

/// Why a record cannot be in an archive.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{record}: {reason}")]
pub struct ArchiveError {
    /// Names the record, such as `item 12`.
    pub record: String,
    pub reason: String,
}

/// Holds the records of an archive to its rules, keeping only what later records are held to.
///
/// Feed the records in the order of `inventory.json`, then call [`finish`](Self::finish). After a
/// refusal the checker is of no further use.
#[derive(Debug)]
pub struct ArchiveChecker {
    last_ids: LastIds,
    item_fields: Vec<FieldDefinition>,
    location_fields: Vec<FieldDefinition>,
    /// Each location's parent
    locations: BTreeMap<i64, Option<i64>>,
}

struct Reason(String);

impl From<&str> for Reason {
    fn from(reason: &str) -> Self {
        Self(reason.to_owned())
    }
}

impl From<ValidationError> for Reason {
    fn from(error: ValidationError) -> Self {
        Self(error.to_string())
    }
}

impl ArchiveChecker {
    /// Fails unless every last ID is from 0 to 2^53 − 1.
    pub fn new(last_ids: LastIds) -> Result<Self, ArchiveError> {
        for (kind, last) in [
            ("item", last_ids.item),
            ("location", last_ids.location),
            ("tag", last_ids.tag),
            ("attachment", last_ids.attachment),
        ] {
            if !(0..=MAX_ARCHIVE_ID).contains(&last) {
                return Err(ArchiveError {
                    record: format!("last {kind} ID"),
                    reason: format!("it must be from 0 to {MAX_ARCHIVE_ID}"),
                });
            }
        }
        Ok(Self {
            last_ids,
            item_fields: Vec::new(),
            location_fields: Vec::new(),
            locations: BTreeMap::new(),
        })
    }

    pub fn field(&mut self, definition: &FieldDefinition) -> Result<(), ArchiveError> {
        let entity = definition.entity_type.as_str();
        let checked = self.check_field(definition);
        named(
            || format!("{entity} field '{}'", definition.key.as_str()),
            checked,
        )
    }

    pub fn location(&mut self, location: &Location) -> Result<(), ArchiveError> {
        let checked = self.check_location(location);
        named(|| format!("location {}", location.id.0), checked)
    }

    /// Checks what only all locations together can show: that every parent exists, and that none
    /// is in a cycle or deeper than [`MAX_LOCATION_DEPTH`].
    pub fn finish(self) -> Result<(), ArchiveError> {
        // `None` while the walk up from a location is still on its way.
        let mut depths: HashMap<i64, Option<usize>> = HashMap::new();
        let refuse = |id: i64, reason: String| ArchiveError {
            record: format!("location {id}"),
            reason,
        };
        for &start in self.locations.keys() {
            let mut walk = Vec::new();
            let mut next = Some(start);
            let mut depth = 0;
            while let Some(id) = next {
                match depths.get(&id) {
                    Some(Some(known)) => {
                        depth = *known;
                        break;
                    }
                    Some(None) => return Err(refuse(id, "it lies inside itself".to_owned())),
                    None => {}
                }
                let Some(&parent) = self.locations.get(&id) else {
                    let child = walk.last().copied().unwrap_or(start);
                    return Err(refuse(child, format!("its parent {id} does not exist")));
                };
                depths.insert(id, None);
                walk.push(id);
                next = parent;
            }
            for id in walk.into_iter().rev() {
                depth += 1;
                if depth > MAX_LOCATION_DEPTH {
                    return Err(refuse(id, ValidationError::LocationTooDeep.to_string()));
                }
                depths.insert(id, Some(depth));
            }
        }
        Ok(())
    }

    fn check_field(&mut self, definition: &FieldDefinition) -> Result<(), Reason> {
        let fields = match definition.entity_type {
            EntityType::Item => &mut self.item_fields,
            EntityType::Location => &mut self.location_fields,
        };
        if fields.iter().any(|field| field.key == definition.key) {
            return Err("the key is used twice".into());
        }
        if fields.len() >= MAX_FIELDS_PER_ENTITY {
            return Err(ValidationError::TooManyFields.into());
        }
        if definition.field.validate()? != definition.field {
            return Err("the name, the unit or a choice has space around it".into());
        }
        fields.push(definition.clone());
        Ok(())
    }

    fn check_location(&mut self, location: &Location) -> Result<(), Reason> {
        let id = location.id.0;
        check_id(id, self.last_ids.location)?;
        check_name(&location.name)?;
        validate_description(&location.description)?;
        check_values(&self.location_fields, &location.extra)?;
        check_time(&location.created_at)?;
        check_time(&location.updated_at)?;
        let parent = location.parent_id.map(|parent| parent.0);
        unused(self.locations.insert(id, parent).is_none())
    }
}

fn named(record: impl FnOnce() -> String, checked: Result<(), Reason>) -> Result<(), ArchiveError> {
    checked.map_err(|Reason(reason)| ArchiveError {
        record: record(),
        reason,
    })
}

fn check_id(id: i64, last: i64) -> Result<(), Reason> {
    if id < 1 {
        return Err("the ID is not positive".into());
    }
    if id > last {
        return Err("the ID is higher than the last one given out".into());
    }
    Ok(())
}

fn unused(is_new: bool) -> Result<(), Reason> {
    if !is_new {
        return Err("the ID is used twice".into());
    }
    Ok(())
}

fn check_name(name: &str) -> Result<(), Reason> {
    if validate_name(name)? != name {
        return Err("the name has space around it".into());
    }
    Ok(())
}

fn check_values(fields: &[FieldDefinition], extra: &Map<String, Value>) -> Result<(), Reason> {
    check_extra(fields, extra)?;
    Ok(check_extra_size(extra)?)
}

/// Takes only the form the server stores, such as `2026-01-31T13:45:00.000Z`.
fn check_time(raw: &str) -> Result<(), Reason> {
    let is_stored_form = raw.strip_suffix('Z').is_some_and(|local| {
        !local.starts_with('-')
            && local
                .parse::<jiff::civil::DateTime>()
                .is_ok_and(|time| format!("{time:.3}") == local)
    });
    if !is_stored_form {
        return Err("a time does not have the form 2026-01-31T13:45:00.000Z".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{FieldKey, FieldType, LocationId};

    const TIME: &str = "2026-01-31T13:45:00.000Z";
    const LAST: LastIds = LastIds {
        item: 9,
        location: 200_000,
        tag: 9,
        attachment: 9,
    };

    fn field() -> FieldDefinition {
        serde_json::from_value(json!({
            "entity_type": "item", "key": "bought", "name": "Bought", "field_type": "date",
            "unit": null, "default_value": null, "choices": [], "multi_choice": false,
            "sort_order": 0,
        }))
        .unwrap()
    }

    fn location(id: i64, parent: Option<i64>) -> Location {
        Location {
            id: LocationId(id),
            name: "Shelf".to_owned(),
            parent_id: parent.map(LocationId),
            description: String::new(),
            extra: Map::new(),
            created_at: TIME.to_owned(),
            updated_at: TIME.to_owned(),
        }
    }

    fn with<T: serde::de::DeserializeOwned>(mut record: Value, change: Value) -> T {
        for (member, value) in change.as_object().unwrap() {
            record[member] = value.clone();
        }
        serde_json::from_value(record).unwrap()
    }

    /// A checker that has taken a field and a location.
    fn fed() -> ArchiveChecker {
        let mut checker = ArchiveChecker::new(LAST).unwrap();
        checker.field(&field()).unwrap();
        checker.location(&location(1, None)).unwrap();
        checker
    }

    #[track_caller]
    fn assert_refused(result: Result<(), ArchiveError>, record: &str, reason: &str) {
        let error = result.expect_err(reason);
        assert_eq!(error.record, record);
        assert!(error.reason.contains(reason), "{error}");
    }

    #[test]
    fn records_that_fit_are_taken() {
        assert_eq!(fed().finish(), Ok(()));
    }

    #[test]
    fn a_location_that_does_not_fit_is_refused_by_name() {
        for (change, reason) in [
            (json!({"id": 0}), "not positive"),
            (json!({"id": 200_001}), "higher than the last one"),
            (json!({"name": " Shelf"}), "space around it"),
            (json!({"name": ""}), "empty"),
            (json!({"description": "a".repeat(16385)}), "description"),
            (
                json!({"extra": {"bought": "2026-01-31"}}),
                "no field 'bought'",
            ),
            (json!({"created_at": "2026-01-31T13:45:00Z"}), "form"),
            (json!({"updated_at": "2026-02-30T13:45:00.000Z"}), "form"),
        ] {
            let location: Location = with(json!(location(2, None)), change);
            let record = format!("location {}", location.id.0);

            assert_refused(fed().location(&location), &record, reason);
        }
        assert_refused(fed().location(&location(1, None)), "location 1", "twice");
    }

    #[test]
    fn a_definition_is_held_to_its_stored_form_and_the_field_limit() {
        assert_refused(fed().field(&field()), "item field 'bought'", "twice");
        let mut other = field();
        other.key = FieldKey::parse("sold").unwrap();
        other.field.name = "Sold ".to_owned();
        assert_refused(fed().field(&other), "item field 'sold'", "space around");
        other.field.name = "Sold".to_owned();
        other.field.unit = Some("kg".to_owned());
        assert_refused(fed().field(&other), "item field 'sold'", "take a unit");

        let mut checker = fed();
        let mut next = field();
        next.field.field_type = FieldType::Text;
        for number in 1..MAX_FIELDS_PER_ENTITY {
            next.key = FieldKey::parse(&format!("f{number}")).unwrap();
            checker.field(&next).unwrap();
        }
        next.key = FieldKey::parse("one_more").unwrap();
        assert_refused(checker.field(&next), "item field 'one_more'", "at most 100");
    }

    #[test]
    fn a_last_id_must_be_one_json_readers_take_exactly() {
        for bad in [-1, 1 << 53] {
            let last = LastIds { tag: bad, ..LAST };

            let error = ArchiveChecker::new(last).unwrap_err();

            assert_eq!(error.record, "last tag ID");
        }
    }

    fn tree(parents: impl IntoIterator<Item = (i64, Option<i64>)>) -> Result<(), ArchiveError> {
        let mut checker = ArchiveChecker::new(LAST).unwrap();
        for (id, parent) in parents {
            checker.location(&location(id, parent)).unwrap();
        }
        checker.finish()
    }

    /// Each location is inside the next one, so every parent comes after its child.
    fn chain(length: i64) -> impl Iterator<Item = (i64, Option<i64>)> {
        (1..=length).map(move |id| (id, (id < length).then_some(id + 1)))
    }

    #[test]
    fn locations_nest_at_most_32_deep_without_cycles() {
        assert_eq!(tree(chain(32)), Ok(()));
        assert_refused(tree(chain(33)), "location 1", "32 deep");
        assert_refused(tree([(1, Some(2))]), "location 1", "parent 2");
        assert_refused(tree([(1, Some(1))]), "location 1", "inside itself");
        // Long enough to overflow the stack of a check that recurses.
        assert_refused(tree(chain(200_000)), "location 199968", "32 deep");
        let ring = (1..=200_000).map(|id| (id, Some(id % 200_000 + 1)));
        assert_refused(tree(ring), "location 1", "inside itself");
    }
}
