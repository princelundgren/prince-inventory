use std::cell::Cell;
use std::fmt;
use std::io::{self, BufRead, Read};

use serde::Deserialize;
use serde::de::{DeserializeOwned, DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};

use crate::{
    ARCHIVE_FORMAT, ARCHIVE_VERSION, ArchiveError, ArchivedAttachment, ArchivedItem,
    ArchivedPerson, Comment, FieldDefinition, LastIds, Location, MAX_ARCHIVE_RECORD_BYTES, Tag,
};

/// One record of an `inventory.json`.
#[derive(Debug, Clone, PartialEq)]
pub enum ArchiveRecord {
    Person(ArchivedPerson),
    Field(FieldDefinition),
    Location(Location),
    Tag(Tag),
    Item(ArchivedItem),
    Attachment(ArchivedAttachment),
    Comment(Comment),
}

/// The `last_ids` of version 1 archives, before comments existed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LastIdsV1 {
    item: i64,
    location: i64,
    tag: i64,
    attachment: i64,
}

/// Reads an `inventory.json`, with no more than one record of it in memory. `begin` gets the
/// format version and the last IDs and returns what `take` is then given with each record in turn.
///
/// Fails at the first refusal by `begin` or `take`, and unless the document has the members of an
/// export in their order. In a record, an unknown member is skipped and an optional one can be left
/// out. It does not hold the records to the rules of an [`ArchiveChecker`](crate::ArchiveChecker).
pub fn read_inventory<S>(
    content: impl BufRead,
    begin: impl FnOnce(u32, LastIds) -> Result<S, ArchiveError>,
    take: impl FnMut(&mut S, ArchiveRecord) -> Result<(), ArchiveError>,
) -> Result<S, ArchiveError> {
    let budget = Cell::new(MAX_ARCHIVE_RECORD_BYTES);
    let mut refusal = None;
    let mut json = serde_json::Deserializer::from_reader(Budgeted {
        content,
        budget: &budget,
    });
    let document = Document {
        begin,
        take,
        budget: &budget,
        refusal: &mut refusal,
    };
    let read = serde::Deserializer::deserialize_map(&mut json, document)
        .and_then(|state| json.end().map(|()| state));
    read.map_err(|error| {
        refusal.unwrap_or_else(|| ArchiveError {
            record: "inventory.json".to_owned(),
            reason: error.to_string(),
        })
    })
}

/// Can be read until the budget is used up, which is renewed for each record.
struct Budgeted<'a, R> {
    content: R,
    budget: &'a Cell<usize>,
}

impl<R: Read> Read for Budgeted<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.budget.get();
        if left == 0 {
            return Err(io::Error::other("a record takes more than 1 MiB"));
        }
        let length = buffer.len().min(left);
        let count = self.content.read(&mut buffer[..length])?;
        self.budget.set(left - count);
        Ok(count)
    }
}

/// The whole of `inventory.json`.
struct Document<'a, B, T> {
    begin: B,
    take: T,
    budget: &'a Cell<usize>,
    refusal: &'a mut Option<ArchiveError>,
}

impl<'de, S, B, T> Visitor<'de> for Document<'_, B, T>
where
    B: FnOnce(u32, LastIds) -> Result<S, ArchiveError>,
    T: FnMut(&mut S, ArchiveRecord) -> Result<(), ArchiveError>,
{
    type Value = S;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the object of an inventory.json")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<S, A::Error> {
        let format: String = member(&mut map, "format")?;
        if format != ARCHIVE_FORMAT {
            return Err(A::Error::custom("it is not one of this program"));
        }
        let version: u32 = member(&mut map, "version")?;
        if !(1..=ARCHIVE_VERSION).contains(&version) {
            return Err(A::Error::custom(format_args!(
                "its version is {version}, and this server reads versions 1 to {ARCHIVE_VERSION}"
            )));
        }
        let last_ids = if version == 1 {
            let v1: LastIdsV1 = member(&mut map, "last_ids")?;
            LastIds {
                item: v1.item,
                location: v1.location,
                tag: v1.tag,
                attachment: v1.attachment,
                comment: 0,
            }
        } else {
            member(&mut map, "last_ids")?
        };
        let mut state = refusing(self.refusal, (self.begin)(version, last_ids))?;

        let mut take = self.take;
        let mut sections = Sections {
            state: &mut state,
            take: |state: &mut S, mut record: ArchiveRecord| {
                // Unknown in an older version, so skipped as any unknown member is.
                if version < 4
                    && let ArchiveRecord::Attachment(attachment) = &mut record
                {
                    attachment.position = None;
                }
                if version < 5
                    && let ArchiveRecord::Comment(comment) = &mut record
                {
                    comment.author = None;
                }
                if version < 6
                    && let ArchiveRecord::Item(item) = &mut record
                {
                    item.item.code = None;
                }
                take(state, record)
            },
            budget: self.budget,
            refusal: self.refusal,
        };
        if version >= 5 {
            sections.read(&mut map, "people", ArchiveRecord::Person)?;
        }
        sections.read(&mut map, "fields", ArchiveRecord::Field)?;
        sections.read(&mut map, "locations", ArchiveRecord::Location)?;
        sections.read(&mut map, "tags", ArchiveRecord::Tag)?;
        sections.read(&mut map, "items", ArchiveRecord::Item)?;
        sections.read(&mut map, "attachments", ArchiveRecord::Attachment)?;
        if version >= 2 {
            sections.read(&mut map, "comments", ArchiveRecord::Comment)?;
        }
        if let Some(unknown) = map.next_key::<String>()? {
            return Err(A::Error::custom(format_args!("unknown member '{unknown}'")));
        }
        Ok(state)
    }
}

struct Sections<'a, S, T> {
    state: &'a mut S,
    take: T,
    budget: &'a Cell<usize>,
    refusal: &'a mut Option<ArchiveError>,
}

impl<S, T> Sections<'_, S, T>
where
    T: FnMut(&mut S, ArchiveRecord) -> Result<(), ArchiveError>,
{
    fn read<'de, A: MapAccess<'de>, R: DeserializeOwned>(
        &mut self,
        map: &mut A,
        name: &str,
        wrap: fn(R) -> ArchiveRecord,
    ) -> Result<(), A::Error> {
        expect_key(map, name)?;
        map.next_value_seed(Section {
            sections: self,
            wrap,
        })
    }
}

struct Section<'a, 'b, S, T, R> {
    sections: &'a mut Sections<'b, S, T>,
    wrap: fn(R) -> ArchiveRecord,
}

impl<'de, S, T, R> DeserializeSeed<'de> for Section<'_, '_, S, T, R>
where
    T: FnMut(&mut S, ArchiveRecord) -> Result<(), ArchiveError>,
    R: DeserializeOwned,
{
    type Value = ();

    fn deserialize<D: serde::Deserializer<'de>>(self, json: D) -> Result<(), D::Error> {
        json.deserialize_seq(self)
    }
}

impl<'de, S, T, R> Visitor<'de> for Section<'_, '_, S, T, R>
where
    T: FnMut(&mut S, ArchiveRecord) -> Result<(), ArchiveError>,
    R: DeserializeOwned,
{
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list of records")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut records: A) -> Result<(), A::Error> {
        let sections = self.sections;
        sections.budget.set(MAX_ARCHIVE_RECORD_BYTES);
        loop {
            let Some(record) = records.next_element::<R>()? else {
                return Ok(());
            };
            let taken = (sections.take)(sections.state, (self.wrap)(record));
            refusing(sections.refusal, taken)?;
            // The comma before the next record is read with it.
            sections.budget.set(MAX_ARCHIVE_RECORD_BYTES + 1);
        }
    }
}

fn expect_key<'de, A: MapAccess<'de>>(map: &mut A, name: &str) -> Result<(), A::Error> {
    match map.next_key::<String>()? {
        Some(key) if key == name => Ok(()),
        Some(key) => Err(A::Error::custom(format_args!(
            "'{key}' is where '{name}' should be"
        ))),
        None => Err(A::Error::custom(format_args!("it has no '{name}'"))),
    }
}

fn member<'de, A: MapAccess<'de>, V: Deserialize<'de>>(
    map: &mut A,
    name: &str,
) -> Result<V, A::Error> {
    expect_key(map, name)?;
    map.next_value()
}

/// Keeps a refusal as it is, since an error of the JSON reader has only a text.
fn refusing<V, E: serde::de::Error>(
    refusal: &mut Option<ArchiveError>,
    result: Result<V, ArchiveError>,
) -> Result<V, E> {
    result.map_err(|error| {
        let text = E::custom(&error);
        *refusal = Some(error);
        text
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{LabelCode, PictureId};

    const TIME: &str = "2026-01-31T13:45:00.000Z";

    fn document() -> Vec<(&'static str, Value)> {
        vec![
            ("format", json!("prince-inventory")),
            ("version", json!(6)),
            (
                "last_ids",
                json!({"item": 4, "location": 3, "tag": 2, "attachment": 1, "comment": 1}),
            ),
            (
                "people",
                json!([{"id": 1, "name": "Ann", "removed": false}]),
            ),
            (
                "fields",
                json!([{
                    "entity_type": "item", "key": "bought", "name": "Bought",
                    "field_type": "date", "unit": null, "default_value": null, "choices": [],
                    "multi_choice": false, "sort_order": 0,
                }]),
            ),
            (
                "locations",
                json!([{
                    "id": 3, "name": "Shelf", "parent_id": null, "description": "", "extra": {},
                    "primary_image_id": null, "created_at": TIME, "updated_at": TIME,
                }]),
            ),
            (
                "tags",
                json!([{"id": 1, "name": "wood"}, {"id": 2, "name": "metal"}]),
            ),
            (
                "items",
                json!([{
                    "id": 4, "code": "0000000004", "name": "Saw", "description": "", "quantity": 1, "location_id": 3,
                    "extra": {"bought": "2026-01-31"}, "archived": false, "picture": null,
                    "image_ids": [], "primary_image_id": null, "created_at": TIME,
                    "updated_at": TIME, "tag_ids": [1, 2],
                }]),
            ),
            (
                "attachments",
                json!([{
                    "id": 1, "entity_type": "item", "entity_id": 4, "filename": "a.txt",
                    "mime_type": "text/plain", "sha256": "0a".repeat(32), "size_bytes": 3,
                    "created_at": TIME, "position": null,
                }]),
            ),
            (
                "comments",
                json!([{
                    "id": 1, "entity_type": "item", "entity_id": 4, "body": "Sharpened",
                    "created_at": TIME, "updated_at": TIME,
                    "author": {"id": 1, "name": "Ann", "removed": false},
                }]),
            ),
        ]
    }

    /// The document as an older version has it, which lists no people.
    fn document_of(version: u32) -> Vec<(&'static str, Value)> {
        let mut members = document();
        members.retain(|(name, _)| *name != "people");
        members[1].1 = json!(version);
        members
    }

    /// The members in their order, which a JSON object of `serde_json` would not keep.
    fn text(members: &[(&str, Value)]) -> String {
        let members: Vec<String> = members
            .iter()
            .map(|(name, value)| format!("\"{name}\":{value}"))
            .collect();
        format!("{{{}}}", members.join(","))
    }

    fn read(text: &str) -> Result<(LastIds, Vec<ArchiveRecord>), ArchiveError> {
        read_inventory(
            text.as_bytes(),
            |_, last_ids| Ok((last_ids, Vec::new())),
            |(_, records), record| {
                records.push(record);
                Ok(())
            },
        )
    }

    fn record_json(record: &ArchiveRecord) -> Value {
        match record {
            ArchiveRecord::Person(record) => json!(record),
            ArchiveRecord::Field(record) => json!(record),
            ArchiveRecord::Location(record) => json!(record),
            ArchiveRecord::Tag(record) => json!(record),
            ArchiveRecord::Item(record) => json!(record),
            ArchiveRecord::Attachment(record) => json!(record),
            ArchiveRecord::Comment(record) => json!(record),
        }
    }

    #[test]
    fn every_record_is_handed_on_in_its_order() {
        let (last_ids, records) = read(&text(&document())).unwrap();

        assert_eq!(
            json!(last_ids),
            json!({"item": 4, "location": 3, "tag": 2, "attachment": 1, "comment": 1})
        );
        let expected: Vec<Value> = document()[3..]
            .iter()
            .flat_map(|(_, section)| section.as_array().unwrap().clone())
            .collect();
        let read: Vec<Value> = records.iter().map(record_json).collect();
        assert_eq!(read, expected);
    }

    #[test]
    fn version_1_documents_without_comments_are_still_read() {
        let mut members = document_of(1);
        members[2].1 = json!({"item": 4, "location": 3, "tag": 2, "attachment": 1});
        members.pop();

        let (last_ids, records) = read(&text(&members)).unwrap();

        assert_eq!(
            json!(last_ids),
            json!({"item": 4, "location": 3, "tag": 2, "attachment": 1, "comment": 0})
        );
        assert_eq!(records.len(), 6);

        let mut with_comments = members.clone();
        with_comments.push(("comments", json!([])));
        let refused = read(&text(&with_comments)).unwrap_err();
        assert!(
            refused.reason.contains("unknown member 'comments'"),
            "{refused}"
        );

        members[2].1 = document()[2].1.clone();
        let refused = read(&text(&members)).unwrap_err();
        assert!(
            refused.reason.contains("unknown field `comment`"),
            "{refused}"
        );
    }

    #[test]
    fn an_item_of_an_older_version_has_no_picture_and_a_later_one_keeps_it() {
        let picture = |members: &[(&str, Value)]| {
            let (_, records) = read(&text(members)).unwrap();
            records.into_iter().find_map(|record| match record {
                ArchiveRecord::Item(item) => Some(item.item.picture),
                _ => None,
            })
        };
        let mut members = document_of(2);
        members[6].1[0].as_object_mut().unwrap().remove("picture");
        assert_eq!(picture(&members), Some(None));

        members[1].1 = json!(3);
        members[6].1[0]["picture"] = json!("saw");
        assert_eq!(
            picture(&members),
            Some(Some(PictureId::parse("saw").unwrap()))
        );

        members[6].1[0]["picture"] = json!("A saw");
        assert!(read(&text(&members)).is_err());
    }

    #[test]
    fn a_position_is_read_from_version_4_on() {
        let position = |version: u32| {
            let mut members = document_of(version);
            members[7].1[0]["position"] = json!(2);
            let (_, records) = read(&text(&members)).unwrap();
            records.into_iter().find_map(|record| match record {
                ArchiveRecord::Attachment(attachment) => Some(attachment.position),
                _ => None,
            })
        };

        assert_eq!(position(3), Some(None));
        assert_eq!(position(4), Some(Some(2)));
    }

    #[test]
    fn a_code_is_read_from_version_6_on() {
        let code = |members: &[(&str, Value)]| {
            let (_, records) = read(&text(members)).unwrap();
            records.into_iter().find_map(|record| match record {
                ArchiveRecord::Item(item) => Some(item.item.code),
                _ => None,
            })
        };

        assert_eq!(
            code(&document()),
            Some(Some(LabelCode::from_random([0, 0, 0, 0, 0, 0, 0, 0, 0, 4])))
        );
        let mut older = document();
        older[1].1 = json!(5);
        assert_eq!(code(&older), Some(None));
    }

    #[test]
    fn people_and_authors_are_read_from_version_5_on() {
        let authors = |members: &[(&str, Value)]| {
            let (_, records) = read(&text(members)).unwrap();
            let people = records
                .iter()
                .filter(|record| matches!(record, ArchiveRecord::Person(_)))
                .count();
            let author = records.into_iter().find_map(|record| match record {
                ArchiveRecord::Comment(comment) => comment.author,
                _ => None,
            });
            (people, author.map(|author| author.name))
        };
        assert_eq!(authors(&document()), (1, Some("Ann".to_owned())));
        assert_eq!(authors(&document_of(4)), (0, None));

        // As releases before version 5 wrote them.
        let mut old = document_of(4);
        let (_, comments) = old.last_mut().unwrap();
        for comment in comments.as_array_mut().unwrap() {
            comment.as_object_mut().unwrap().remove("author");
        }
        assert_eq!(authors(&old), (0, None));

        let mut listing = document();
        listing[1].1 = json!(4);
        let refused = read(&text(&listing)).unwrap_err();

        assert!(
            refused
                .reason
                .contains("'people' is where 'fields' should be"),
            "{refused}"
        );
    }

    #[test]
    fn what_an_export_would_not_write_is_refused() {
        let changed = |name: &str, value: Value| {
            let mut members = document();
            let member = members.iter_mut().find(|(known, _)| *known == name);
            member.unwrap().1 = value;
            text(&members)
        };
        let mut swapped = document();
        swapped.swap(4, 5);
        let mut short = document();
        short.pop();
        let mut long = document();
        long.push(("more", json!([])));
        let whole = text(&document());
        for (text, reason) in [
            (changed("format", json!("other")), "not one of this program"),
            (changed("version", json!(0)), "its version is 0"),
            (changed("version", json!(7)), "its version is 7"),
            (changed("last_ids", json!({"item": 4})), "missing field"),
            (changed("tags", json!({"id": 1})), "a list of records"),
            (changed("tags", json!([{"id": 1}])), "missing field `name`"),
            (text(&swapped), "'locations' is where 'fields' should be"),
            (text(&short), "no 'comments'"),
            (text(&long), "unknown member 'more'"),
            (format!("{whole}{whole}"), "trailing"),
            (whole[..whole.len() - 1].to_owned(), "EOF"),
            ("[]".to_owned(), "the object of an inventory.json"),
        ] {
            let error = read(&text).expect_err(reason);

            assert_eq!(error.record, "inventory.json");
            assert!(error.reason.contains(reason), "{error}");
        }
    }

    #[test]
    fn a_refusal_ends_the_reading_and_comes_back_as_it_is() {
        let refusal = || ArchiveError {
            record: "tag 1".to_owned(),
            reason: "no".to_owned(),
        };
        let mut seen = 0;

        let at_a_record = read_inventory(
            text(&document()).as_bytes(),
            |_, _| Ok(()),
            |(), record| {
                seen += 1;
                match record {
                    ArchiveRecord::Tag(_) => Err(refusal()),
                    _ => Ok(()),
                }
            },
        );
        let at_the_start = read_inventory(
            text(&document()).as_bytes(),
            |_, _| Err::<(), _>(refusal()),
            |(), _| Ok(()),
        );

        assert_eq!(at_a_record, Err(refusal()));
        assert_eq!(seen, 4);
        assert_eq!(at_the_start, Err(refusal()));
    }

    #[test]
    fn a_record_can_take_one_mebibyte_and_no_more() {
        let tag = |length: usize| {
            let tag = |name: String| json!({"id": 1, "name": name});
            let frame = tag(String::new()).to_string().len();
            tag("a".repeat(length - frame))
        };
        let read_tags = |tags: Value| {
            let mut members = document();
            members[6].1 = tags;
            read(&text(&members))
        };
        let largest = tag(MAX_ARCHIVE_RECORD_BYTES);
        let too_large = tag(MAX_ARCHIVE_RECORD_BYTES + 1);

        let (_, records) = read_tags(json!([largest, largest])).unwrap();

        assert_eq!(records.len(), 8);
        for tags in [json!([too_large]), json!([largest, too_large])] {
            let refused = read_tags(tags).unwrap_err();
            assert!(refused.reason.contains("more than 1 MiB"), "{refused}");
        }
    }

    #[test]
    fn in_a_record_an_unknown_member_is_skipped_and_an_optional_one_can_be_left_out() {
        let expected = read(&text(&document())).unwrap();
        let mut members = document();
        let mut left_out = 0;
        for (_, section) in &mut members[3..] {
            for record in section.as_array_mut().unwrap() {
                let record = record.as_object_mut().unwrap();
                let before = record.len();
                record.retain(|_, value| !value.is_null());
                left_out += before - record.len();
                record.insert("later".to_owned(), json!({"nested": [1, 2]}));
            }
        }
        assert!(left_out > 0);

        assert_eq!(read(&text(&members)).unwrap(), expected);
    }
}
