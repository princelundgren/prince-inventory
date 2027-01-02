//! The `inventory.json` of an archive: an object with `format`, `version`, `last_ids`, (from
//! version 5) `people`, `fields`, `locations`, `tags`, `items`, `attachments` and (from version 2)
//! `comments`, in that order, so that it can be written and read one record at a time.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::{
    Attachment, AttachmentTarget, Comment, CommentTarget, EntityType, FieldDefinition, Item,
    LabelCode, Location, MAX_FIELDS_PER_ENTITY, MAX_LOCATION_DEPTH, PersonId, Tag, TagId,
    ValidationError, check_extra, check_extra_size, inline_image_mime, tag_name_key,
    validate_comment, validate_description, validate_name,
};

/// The `format` of `inventory.json`.
pub const ARCHIVE_FORMAT: &str = "prince-inventory";
/// The `version` of `inventory.json`.
pub const ARCHIVE_VERSION: u32 = 6;
/// The most bytes `inventory.json` can have.
pub const MAX_ARCHIVE_JSON_BYTES: u64 = 256 * 1024 * 1024;
/// The most bytes one record of `inventory.json` can have.
pub const MAX_ARCHIVE_RECORD_BYTES: usize = 1024 * 1024;
/// The highest ID a record of an archive can have, which every JSON reader takes exactly.
const MAX_ARCHIVE_ID: i64 = (1 << 53) - 1;
/// The highest last ID a restore takes: far enough below [`MAX_ARCHIVE_ID`] that the records added
/// afterwards can still be exported.
const MAX_RESTORED_ID: i64 = 1 << 52;
/// The most tags an archive can have. Their names stay in memory while it is checked.
const MAX_ARCHIVE_TAGS: usize = 1_000_000;
/// The most people an archive can list. Their names stay in memory while it is checked.
pub const MAX_ARCHIVE_PEOPLE: usize = 10_000;
/// The most bytes the tag names of all items can take together. The search index holds a tag's name
/// once for each item with it, while an archive repeats only its ID.
const MAX_TAGGED_BYTES: usize = 256 * 1024 * 1024;

/// The last ID given out for each kind of record, 0 when none was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastIds {
    pub item: i64,
    pub location: i64,
    pub tag: i64,
    pub attachment: i64,
    pub comment: i64,
}

/// Someone an archive lists, removed or not, without any way to sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedPerson {
    pub id: PersonId,
    pub name: String,
    pub removed: bool,
}

/// An item with the IDs of its tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedItem {
    #[serde(flatten)]
    pub item: Item,
    pub tag_ids: Vec<TagId>,
}

/// An attachment with its place among the pictures of its item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchivedAttachment {
    #[serde(flatten)]
    pub attachment: Attachment,
    /// Lower comes first, and `None` means not put in order. Only an inline image of an item can
    /// have a position.
    #[serde(default)]
    pub position: Option<u32>,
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
    people: HashMap<i64, ArchivedPerson>,
    person_names: HashSet<String>,
    item_fields: Vec<FieldDefinition>,
    location_fields: Vec<FieldDefinition>,
    /// Each location's parent
    locations: BTreeMap<i64, Option<i64>>,
    /// How many bytes each tag's name has
    tags: HashMap<i64, usize>,
    tagged_bytes: usize,
    tag_names: HashSet<String>,
    items: HashSet<i64>,
    /// Whether every item has to have a code
    needs_codes: bool,
    codes: HashSet<LabelCode>,
    attachments: HashSet<i64>,
    comments: HashSet<i64>,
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
    /// For an export. Fails unless every last ID is from 0 to 2^53 − 1.
    pub fn new(last_ids: LastIds) -> Result<Self, ArchiveError> {
        Self::with_rules(ARCHIVE_VERSION, last_ids, MAX_ARCHIVE_ID)
    }

    /// For a restore of an archive of `version`. Fails unless every last ID is from 0 to 2^52.
    pub fn for_restore(version: u32, last_ids: LastIds) -> Result<Self, ArchiveError> {
        Self::with_rules(version, last_ids, MAX_RESTORED_ID)
    }

    fn with_rules(version: u32, last_ids: LastIds, max: i64) -> Result<Self, ArchiveError> {
        for (kind, last) in [
            ("item", last_ids.item),
            ("location", last_ids.location),
            ("tag", last_ids.tag),
            ("attachment", last_ids.attachment),
            ("comment", last_ids.comment),
        ] {
            if !(0..=max).contains(&last) {
                return Err(ArchiveError {
                    record: format!("last {kind} ID"),
                    reason: format!("it must be from 0 to {max}"),
                });
            }
        }
        Ok(Self {
            last_ids,
            people: HashMap::new(),
            person_names: HashSet::new(),
            item_fields: Vec::new(),
            location_fields: Vec::new(),
            locations: BTreeMap::new(),
            tags: HashMap::new(),
            tagged_bytes: 0,
            tag_names: HashSet::new(),
            items: HashSet::new(),
            needs_codes: version >= 6,
            codes: HashSet::new(),
            attachments: HashSet::new(),
            comments: HashSet::new(),
        })
    }

    pub fn person(&mut self, person: &ArchivedPerson) -> Result<(), ArchiveError> {
        let checked = self.check_person(person);
        named(|| format!("person {}", person.id.0), checked)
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

    pub fn tag(&mut self, tag: &Tag) -> Result<(), ArchiveError> {
        let checked = self.check_tag(tag);
        named(|| format!("tag {}", tag.id.0), checked)
    }

    pub fn item(&mut self, item: &ArchivedItem) -> Result<(), ArchiveError> {
        let checked = self.check_item(item);
        named(|| format!("item {}", item.item.id.0), checked)
    }

    pub fn attachment(&mut self, archived: &ArchivedAttachment) -> Result<(), ArchiveError> {
        let checked = self.check_attachment(archived);
        named(
            || format!("attachment {}", archived.attachment.id.0),
            checked,
        )
    }

    pub fn comment(&mut self, comment: &Comment) -> Result<(), ArchiveError> {
        let checked = self.check_comment(comment);
        named(|| format!("comment {}", comment.id.0), checked)
    }

    /// Checks what only all records together can show: that every picture attachment and every
    /// parent location exists, and that no location is in a cycle or deeper than
    /// [`MAX_LOCATION_DEPTH`].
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

    fn check_person(&mut self, person: &ArchivedPerson) -> Result<(), Reason> {
        let id = person.id.0;
        // People have no last ID, since a restore does not keep theirs.
        if !(1..=MAX_ARCHIVE_ID).contains(&id) {
            return Err(Reason(format!("the ID must be from 1 to {MAX_ARCHIVE_ID}")));
        }
        check_name(&person.name)?;
        if self.people.len() >= MAX_ARCHIVE_PEOPLE {
            return Err(Reason(format!(
                "an archive can list at most {MAX_ARCHIVE_PEOPLE} people"
            )));
        }
        unused(self.people.insert(id, person.clone()).is_none())?;
        if !self.person_names.insert(person.name.to_lowercase()) {
            return Err("another person has the same name".into());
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

    fn check_tag(&mut self, tag: &Tag) -> Result<(), Reason> {
        check_id(tag.id.0, self.last_ids.tag)?;
        check_name(&tag.name)?;
        if self.tags.len() >= MAX_ARCHIVE_TAGS {
            return Err(Reason(format!(
                "an archive can have at most {MAX_ARCHIVE_TAGS} tags"
            )));
        }
        unused(self.tags.insert(tag.id.0, tag.name.len()).is_none())?;
        if !self.tag_names.insert(tag_name_key(&tag.name)) {
            return Err("another tag has the same name".into());
        }
        Ok(())
    }

    fn check_item(&mut self, archived: &ArchivedItem) -> Result<(), Reason> {
        let item = &archived.item;
        check_id(item.id.0, self.last_ids.item)?;
        check_name(&item.name)?;
        validate_description(&item.description)?;
        check_values(&self.item_fields, &item.extra)?;
        check_time(&item.created_at)?;
        check_time(&item.updated_at)?;
        if let Some(location) = item.location_id
            && !self.locations.contains_key(&location.0)
        {
            return Err(Reason(format!("location {} does not exist", location.0)));
        }
        let mut tagged = HashSet::new();
        for tag in &archived.tag_ids {
            let Some(name_bytes) = self.tags.get(&tag.0) else {
                return Err(Reason(format!("tag {} does not exist", tag.0)));
            };
            if !tagged.insert(tag.0) {
                return Err(Reason(format!("tag {} is on it twice", tag.0)));
            }
            self.tagged_bytes += name_bytes;
            if self.tagged_bytes > MAX_TAGGED_BYTES {
                return Err(Reason(format!(
                    "the tag names of all items up to it take more than {MAX_TAGGED_BYTES} bytes"
                )));
            }
        }
        unused(self.items.insert(item.id.0))?;
        match &item.code {
            Some(code) if !self.codes.insert(code.clone()) => {
                return Err("another item has the same code".into());
            }
            None if self.needs_codes => return Err("it has no code".into()),
            _ => {}
        }
        Ok(())
    }

    fn check_attachment(&mut self, archived: &ArchivedAttachment) -> Result<(), Reason> {
        let attachment = &archived.attachment;
        check_id(attachment.id.0, self.last_ids.attachment)?;
        let target = attachment.target;
        let exists = match target {
            AttachmentTarget::Item(id) => self.items.contains(&id.0),
            AttachmentTarget::Location(id) => self.locations.contains_key(&id.0),
        };
        if !exists {
            return Err(Reason(format!(
                "{} {} does not exist",
                target.entity_type().as_str(),
                target.entity_id()
            )));
        }
        if attachment.size_bytes < 0 {
            return Err("the size is negative".into());
        }
        check_time(&attachment.created_at)?;
        let is_item_picture = matches!(target, AttachmentTarget::Item(_))
            && inline_image_mime(attachment.mime_type.as_str()).is_some();
        if archived.position.is_some() && !is_item_picture {
            return Err("only an image of an item has a position".into());
        }
        unused(self.attachments.insert(attachment.id.0))
    }

    fn check_comment(&mut self, comment: &Comment) -> Result<(), Reason> {
        check_id(comment.id.0, self.last_ids.comment)?;
        let target = comment.target;
        let exists = match target {
            CommentTarget::Item(id) => self.items.contains(&id.0),
            CommentTarget::Location(id) => self.locations.contains_key(&id.0),
        };
        if !exists {
            return Err(Reason(format!(
                "{} {} does not exist",
                target.entity_type().as_str(),
                target.entity_id()
            )));
        }
        if validate_comment(&comment.body)? != comment.body {
            return Err("the body has space around it".into());
        }
        check_time(&comment.created_at)?;
        check_time(&comment.updated_at)?;
        if let Some(author) = &comment.author {
            let id = author.id.0;
            let Some(person) = self.people.get(&id) else {
                return Err(Reason(format!("person {id} is not listed")));
            };
            if person.name != author.name || person.removed != author.removed {
                return Err(Reason(format!("its author differs from person {id}")));
            }
        }
        unused(self.comments.insert(comment.id.0))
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
    use crate::{FieldKey, FieldType, LocationId, PersonId};

    const TIME: &str = "2026-01-31T13:45:00.000Z";
    const LAST: LastIds = LastIds {
        item: 9,
        location: 200_000,
        tag: 9,
        attachment: 9,
        comment: 9,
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
            primary_image_id: None,
            created_at: TIME.to_owned(),
            updated_at: TIME.to_owned(),
        }
    }

    fn tag(id: i64, name: &str) -> Tag {
        Tag {
            id: TagId(id),
            name: name.to_owned(),
        }
    }

    fn with<T: serde::de::DeserializeOwned>(mut record: Value, change: Value) -> T {
        for (member, value) in change.as_object().unwrap() {
            record[member] = value.clone();
        }
        serde_json::from_value(record).unwrap()
    }

    fn item(change: Value) -> ArchivedItem {
        let item = json!({
            "id": 2, "code": "0000000002", "name": "Saw", "description": "", "quantity": 1, "location_id": 1,
            "extra": {"bought": "2026-01-31"}, "archived": false,
            "created_at": TIME, "updated_at": TIME, "tag_ids": [1],
        });
        with(item, change)
    }

    fn attachment(change: Value) -> ArchivedAttachment {
        let attachment = json!({
            "id": 1, "entity_type": "item", "entity_id": 2, "filename": "a.txt",
            "mime_type": "text/plain", "sha256": "0a".repeat(32), "size_bytes": 3,
            "created_at": TIME,
        });
        with(attachment, change)
    }

    fn comment(change: Value) -> Comment {
        let comment = json!({
            "id": 1, "entity_type": "item", "entity_id": 2, "body": "Replaced chuck",
            "created_at": TIME, "updated_at": TIME,
        });
        with(comment, change)
    }

    /// A checker that has taken one record of each kind.
    fn fed() -> ArchiveChecker {
        let mut checker = ArchiveChecker::new(LAST).unwrap();
        checker.field(&field()).unwrap();
        let mut zone = field();
        zone.entity_type = EntityType::Location;
        zone.key = FieldKey::parse("zone").unwrap();
        checker.field(&zone).unwrap();
        let mut shelf = location(1, None);
        shelf.extra.insert("zone".to_owned(), json!("2026-01-31"));
        checker.location(&shelf).unwrap();
        checker.tag(&tag(1, "Ärlig")).unwrap();
        checker.item(&item(json!({}))).unwrap();
        checker.attachment(&attachment(json!({}))).unwrap();
        checker.comment(&comment(json!({}))).unwrap();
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
        let mut checker = fed();
        let on_location = json!({"id": 2, "entity_type": "location", "entity_id": 1});
        checker
            .attachment(&attachment(on_location.clone()))
            .unwrap();
        checker.comment(&comment(on_location)).unwrap();

        assert_eq!(checker.finish(), Ok(()));
    }

    #[test]
    fn a_code_is_needed_from_version_6_and_is_never_shared() {
        let without = item(json!({"id": 3, "code": null}));
        let shared = item(json!({"id": 3}));

        assert_refused(fed().item(&without), "item 3", "no code");
        assert_refused(fed().item(&shared), "item 3", "same code");
        let mut older = ArchiveChecker::for_restore(5, LAST).unwrap();
        older
            .item(&item(
                json!({"code": null, "extra": {}, "location_id": null, "tag_ids": []}),
            ))
            .unwrap();
    }

    #[test]
    fn only_an_image_of_an_item_has_a_position() {
        let placed = |change: Value| {
            let mut placed = attachment(json!({"id": 2, "mime_type": "IMAGE/PNG; x=1"}));
            placed.position = Some(0);
            let mut placed = serde_json::to_value(placed).unwrap();
            for (member, value) in change.as_object().unwrap() {
                placed[member] = value.clone();
            }
            serde_json::from_value::<ArchivedAttachment>(placed).unwrap()
        };

        assert_eq!(fed().attachment(&placed(json!({}))), Ok(()));
        for change in [
            json!({"mime_type": "text/plain"}),
            json!({"entity_type": "location", "entity_id": 1}),
        ] {
            assert_refused(
                fed().attachment(&placed(change)),
                "attachment 2",
                "only an image of an item",
            );
        }
    }

    #[test]
    fn a_record_that_does_not_fit_is_refused_by_name() {
        for (change, reason) in [
            (json!({"id": 0}), "not positive"),
            (json!({"id": 10}), "higher than the last one"),
            (json!({"name": " Saw"}), "space around it"),
            (json!({"name": ""}), "empty"),
            (json!({"description": "a".repeat(16385)}), "description"),
            (json!({"extra": {"sold": "x"}}), "no field 'sold'"),
            (json!({"extra": {"bought": "yesterday"}}), "calendar date"),
            (json!({"location_id": 3}), "location 3 does not exist"),
            (json!({"tag_ids": [2]}), "tag 2 does not exist"),
            (json!({"tag_ids": [1, 1]}), "twice"),
            (json!({"created_at": "2026-01-31T13:45:00Z"}), "form"),
            (json!({"updated_at": "2026-02-30T13:45:00.000Z"}), "form"),
            (json!({"updated_at": "-000001-01-31T13:45:00.000Z"}), "form"),
        ] {
            let item = item(change);
            let record = format!("item {}", item.item.id.0);

            assert_refused(fed().item(&item), &record, reason);
        }
        assert_refused(fed().item(&item(json!({}))), "item 2", "used twice");
        for (change, reason) in [
            (json!({"id": 10}), "higher than the last one"),
            (json!({"created_at": "2026-01-31"}), "form"),
            (json!({"entity_id": 3}), "item 3 does not exist"),
            (
                json!({"entity_type": "location"}),
                "location 2 does not exist",
            ),
            (json!({"size_bytes": -1}), "negative"),
            (json!({}), "used twice"),
        ] {
            let attachment = attachment(change);
            let record = format!("attachment {}", attachment.attachment.id.0);

            assert_refused(fed().attachment(&attachment), &record, reason);
        }
        for (change, reason) in [
            (json!({"id": 0}), "not positive"),
            (json!({"id": 10}), "higher than the last one"),
            (json!({"entity_id": 3}), "item 3 does not exist"),
            (
                json!({"entity_type": "location"}),
                "location 2 does not exist",
            ),
            (json!({"body": ""}), "empty"),
            (json!({"body": " Note"}), "space around it"),
            (json!({"body": "a".repeat(16385)}), "comment"),
            (json!({"created_at": "2026-01-31"}), "form"),
            (json!({"updated_at": "2026-01-31"}), "form"),
            (json!({}), "used twice"),
        ] {
            let comment = comment(change);
            let record = format!("comment {}", comment.id.0);

            assert_refused(fed().comment(&comment), &record, reason);
        }
        for (change, reason) in [
            (json!({"id": 0}), "not positive"),
            (json!({"name": " Shelf"}), "space around it"),
            (json!({"description": "a".repeat(16385)}), "description"),
            (json!({"extra": {"bought": "2026-01-31"}}), "no field"),
            (json!({"created_at": "2026-01-31"}), "form"),
            (json!({"updated_at": "2026-01-31"}), "form"),
        ] {
            let location: Location = with(json!(location(2, None)), change);
            let record = format!("location {}", location.id.0);

            assert_refused(fed().location(&location), &record, reason);
        }
        assert_refused(fed().location(&location(1, None)), "location 1", "twice");
        assert_refused(fed().tag(&tag(0, "Metal")), "tag 0", "not positive");
        assert_refused(fed().tag(&tag(2, " Metal")), "tag 2", "space around it");
        assert_refused(fed().tag(&tag(2, "äRLIG")), "tag 2", "same name");
        assert_refused(fed().tag(&tag(1, "Metal")), "tag 1", "used twice");
    }

    fn person(id: i64, name: &str) -> ArchivedPerson {
        ArchivedPerson {
            id: PersonId(id),
            name: name.to_owned(),
            removed: false,
        }
    }

    #[test]
    fn a_person_is_listed_once_by_id_and_by_name() {
        let mut checker = fed();
        checker.person(&person(1, "Ärlig")).unwrap();

        for (refused, record, reason) in [
            (person(1, "Bo"), "person 1", "used twice"),
            (person(2, "äRLIG"), "person 2", "same name"),
            (person(0, "Bo"), "person 0", "from 1 to"),
            (
                person(1 << 53, "Bo"),
                "person 9007199254740992",
                "from 1 to",
            ),
            (person(3, " Bo"), "person 3", "space around it"),
            (person(3, ""), "person 3", "empty"),
        ] {
            let mut checker = fed();
            checker.person(&person(1, "Ärlig")).unwrap();

            assert_refused(checker.person(&refused), record, reason);
        }
    }

    #[test]
    fn the_author_of_a_comment_is_a_listed_person_as_listed() {
        let written_by = |author: Value| {
            let mut checker = fed();
            checker.person(&person(1, "Ann")).unwrap();
            checker.comment(&comment(json!({"id": 2, "author": author})))
        };

        let listed = json!({"id": 1, "name": "Ann", "removed": false});
        assert_eq!(written_by(listed), Ok(()));
        for (author, reason) in [
            (
                json!({"id": 2, "name": "Ann", "removed": false}),
                "person 2 is not listed",
            ),
            (
                json!({"id": 1, "name": "ann", "removed": false}),
                "differs from person 1",
            ),
            (
                json!({"id": 1, "name": "Ann", "removed": true}),
                "differs from person 1",
            ),
        ] {
            assert_refused(written_by(author), "comment 2", reason);
        }
    }

    #[test]
    fn custom_values_are_held_to_the_size_limit() {
        let mut checker = fed();
        let mut note = field();
        note.field.field_type = FieldType::Text;
        let mut values = Map::new();
        for number in 0..5 {
            note.key = FieldKey::parse(&format!("note{number}")).unwrap();
            checker.field(&note).unwrap();
            let longest = "🔧".repeat(crate::field::MAX_FIELD_VALUE_LEN);
            values.insert(format!("note{number}"), json!(longest));
        }
        let large = item(json!({"id": 3, "code": "0000000003", "extra": values}));

        assert_refused(checker.item(&large), "item 3", "65536");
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
        for good in [0, (1 << 53) - 1] {
            ArchiveChecker::new(LastIds { tag: good, ..LAST }).unwrap();
        }
    }

    #[test]
    fn a_restore_leaves_room_for_the_ids_after_the_last_one() {
        let last = |tag| ArchiveChecker::for_restore(ARCHIVE_VERSION, LastIds { tag, ..LAST });

        last(1 << 52).unwrap();
        for bad in [-1, (1 << 52) + 1] {
            assert_eq!(last(bad).unwrap_err().record, "last tag ID");
        }
    }

    #[test]
    fn an_archive_has_at_most_a_million_tags() {
        let last = LastIds {
            tag: 2_000_000,
            ..LAST
        };
        let mut checker = ArchiveChecker::new(last).unwrap();
        checker.tags = (1..1_000_000).map(|id| (id, 1)).collect();

        checker.tag(&tag(1_000_000, "last")).unwrap();
        let one_more = checker.tag(&tag(1_000_001, "one more"));

        assert_refused(one_more, "tag 1000001", "at most 1000000 tags");
    }

    #[test]
    fn an_archive_lists_at_most_10_000_people() {
        let mut checker = fed();
        checker.people = (1..10_000).map(|id| (id, person(id, "listed"))).collect();

        checker.person(&person(10_000, "last")).unwrap();
        let one_more = checker.person(&person(10_001, "one more"));

        assert_refused(one_more, "person 10001", "at most 10000 people");
    }

    #[test]
    fn the_tag_names_of_all_items_take_at_most_256_mib() {
        let mut checker = fed();
        checker.tag(&tag(2, "four")).unwrap();
        checker.tagged_bytes = 256 * 1024 * 1024 - 8;
        let next = |id| item(json!({"id": id, "code": format!("{id:010}"), "tag_ids": [2]}));

        checker.item(&next(3)).unwrap();
        checker.item(&next(4)).unwrap();

        assert_refused(checker.item(&next(5)), "item 5", "more than 268435456");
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
        let parents_first = |length| (1..=length).map(|id| (id, (id > 1).then_some(id - 1)));
        assert_eq!(tree(parents_first(32)), Ok(()));
        assert_refused(tree(parents_first(33)), "location 33", "32 deep");
        assert_refused(tree([(1, Some(2))]), "location 1", "parent 2");
        assert_refused(tree([(1, Some(1))]), "location 1", "inside itself");
        // Long enough to overflow the stack of a check that recurses.
        assert_refused(tree(chain(200_000)), "location 199968", "32 deep");
        let ring = (1..=200_000).map(|id| (id, Some(id % 200_000 + 1)));
        assert_refused(tree(ring), "location 1", "inside itself");
    }
}
