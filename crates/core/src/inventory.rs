use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{AttachmentId, PictureId, ValidationError};

macro_rules! id_type {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub i64);
    )*};
}

id_type! {
    /// Identifies an item; never reused.
    ItemId,
    /// Identifies a location; never reused.
    LocationId,
    /// Identifies a tag; never reused.
    TagId,
}

/// A whole number of things, never negative.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
#[cfg_attr(feature = "openapi", schema(value_type = i64, minimum = 0))]
pub struct Quantity(i64);

impl Quantity {
    pub const ONE: Self = Self(1);

    /// Rejects negative values.
    pub fn new(value: i64) -> Result<Self, ValidationError> {
        if value < 0 {
            return Err(ValidationError::NegativeQuantity(value));
        }
        Ok(Self(value))
    }

    pub fn get(self) -> i64 {
        self.0
    }
}

impl TryFrom<i64> for Quantity {
    type Error = ValidationError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<Quantity> for i64 {
    fn from(quantity: Quantity) -> Self {
        quantity.0
    }
}

const LABEL_CODE_LEN: usize = 10;
/// Crockford's base32 in lower case, which leaves out `i`, `l`, `o` and `u`.
const LABEL_CODE_ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// What a printed label knows its record by: 10 characters of lower-case Crockford base32.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LabelCode(String);

impl LabelCode {
    /// Lower-cases `raw`. Fails unless it is then 10 characters of the alphabet.
    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        // The length first, so that a long input is refused without being copied.
        if raw.len() != LABEL_CODE_LEN {
            return Err(ValidationError::InvalidLabelCode);
        }
        let code = raw.to_ascii_lowercase();
        if !code.bytes().all(|b| LABEL_CODE_ALPHABET.contains(&b)) {
            return Err(ValidationError::InvalidLabelCode);
        }
        Ok(Self(code))
    }

    /// One character for each byte, of which the low five bits count.
    pub fn from_random(bytes: [u8; LABEL_CODE_LEN]) -> Self {
        let character = |byte: u8| char::from(LABEL_CODE_ALPHABET[usize::from(byte & 31)]);
        Self(bytes.into_iter().map(character).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for LabelCode {
    type Error = ValidationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<LabelCode> for String {
    fn from(value: LabelCode) -> Self {
        value.0
    }
}

/// A stored item. Timestamps are UTC RFC 3339.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// The item's label code, which never changes.
    // Missing only as read from an archive of version 5 or earlier.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true, value_type = LabelCode))]
    pub code: Option<LabelCode>,
    pub name: String,
    pub description: String,
    pub quantity: Quantity,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    // Archives of versions 1 to 5 call it `location_id`.
    #[serde(alias = "location_id")]
    pub parent_id: Option<LocationId>,
    pub extra: Map<String, Value>,
    pub archived: bool,
    /// The picture library name whose drawing stands in while the item has no inline image, or
    /// `null`.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub picture: Option<PictureId>,
    /// The item's inline images, its pictures: those put in order first, in that order, then the
    /// others, oldest first. At most 1000 are listed. Derived, so it cannot be set.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub image_ids: Vec<AttachmentId>,
    /// The first of `image_ids`, the picture to show, or `null`. Derived, so it cannot be set.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub primary_image_id: Option<AttachmentId>,
    pub created_at: String,
    pub updated_at: String,
}

/// The writable fields of an item. Read from JSON, only `name` is required and an unknown member
/// is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDraft {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "one")]
    pub quantity: Quantity,
    #[serde(default)]
    pub parent_id: Option<LocationId>,
    #[serde(default)]
    pub extra: Map<String, Value>,
    #[serde(default)]
    pub archived: bool,
    /// The picture library name whose drawing stands in while the item has no inline image.
    // Left out when there is none, which a server older than pictures would refuse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<PictureId>,
    /// Tags to put on the item.
    #[serde(default)]
    pub tag_ids: Vec<TagId>,
}

fn one() -> Quantity {
    Quantity::ONE
}

impl ItemDraft {
    /// One unarchived item with the given name and nothing else set.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: String::new(),
            quantity: Quantity::ONE,
            parent_id: None,
            extra: Map::new(),
            archived: false,
            picture: None,
            tag_ids: Vec::new(),
        }
    }
}

/// A stored location. Timestamps are UTC RFC 3339.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub id: LocationId,
    pub name: String,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub parent_id: Option<LocationId>,
    pub description: String,
    pub extra: Map<String, Value>,
    /// The oldest attachment that is an inline image, or `null`. Derived, so it cannot be set.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub primary_image_id: Option<AttachmentId>,
    pub created_at: String,
    pub updated_at: String,
}

/// A location with the locations in it, ordered by name.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocationNode {
    pub id: LocationId,
    pub name: String,
    #[cfg_attr(feature = "openapi", schema(no_recursion))]
    pub children: Vec<LocationNode>,
}

/// The writable fields of a location. Read from JSON, only `name` is required and an unknown
/// member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationDraft {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<LocationId>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub extra: Map<String, Value>,
}

impl LocationDraft {
    /// A top-level location with the given name and nothing else set.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            parent_id: None,
            description: String::new(),
            extra: Map::new(),
        }
    }
}

/// What deleting a location does with the items and child locations in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteMode {
    /// Delete only an empty location.
    RefuseIfNotEmpty,
    /// Move items and direct children to another location.
    ReassignTo(LocationId),
    /// Unassign items and move direct children up to the deleted location's parent.
    Unlink,
}

/// The name to create a tag with or to rename one to.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagDraft {
    pub name: String,
}

/// How much to add to an item's quantity; a negative `delta` takes away.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuantityAdjustment {
    pub delta: i64,
}

/// What no two tags can share: the name, ignoring case.
pub fn tag_name_key(name: &str) -> String {
    name.to_lowercase()
}

/// A label on items; names are unique ignoring case.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: TagId,
    pub name: String,
}

/// A tag with how many matching items hold it.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagCount {
    pub id: TagId,
    pub name: String,
    pub count: i64,
}

/// The lowest and highest of one property among some items, both included.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span<T> {
    pub low: T,
    pub high: T,
}

/// How far the properties of the matching items reach; each is `null` when no item matches.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRanges {
    pub quantity: Option<Span<i64>>,
    pub created_at: Option<Span<String>>,
    pub updated_at: Option<Span<String>>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_label_code_is_made_of_five_bits_of_each_byte() {
        assert_eq!(LabelCode::from_random([0; 10]).as_str(), "0000000000");
        assert_eq!(LabelCode::from_random([31; 10]).as_str(), "zzzzzzzzzz");
        assert_eq!(LabelCode::from_random([32; 10]).as_str(), "0000000000");
    }

    #[test]
    fn a_label_code_is_ten_characters_of_the_alphabet_in_either_case() {
        let code = LabelCode::parse("ABCDE12345").unwrap();
        assert_eq!(code.as_str(), "abcde12345");
        for bad in [
            "abcde1234i",
            "abcde1234l",
            "abcde1234o",
            "abcde1234u",
            "abcde1234",
            "abcde123456",
        ] {
            assert_eq!(
                LabelCode::parse(bad),
                Err(ValidationError::InvalidLabelCode),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_draft_needs_only_a_name() {
        let item: ItemDraft = serde_json::from_value(json!({"name": "saw"})).unwrap();
        let location: LocationDraft = serde_json::from_value(json!({"name": "bin"})).unwrap();

        assert_eq!(item, ItemDraft::new("saw"));
        assert_eq!(location, LocationDraft::new("bin"));
        assert!(serde_json::from_value::<ItemDraft>(json!({})).is_err());
        assert!(serde_json::from_value::<LocationDraft>(json!({})).is_err());
    }

    #[test]
    fn a_draft_refuses_an_unknown_member() {
        let typo = json!({"name": "x", "quantiy": 2});

        assert!(serde_json::from_value::<ItemDraft>(typo.clone()).is_err());
        assert!(serde_json::from_value::<LocationDraft>(typo).is_err());
    }

    #[test]
    fn an_item_draft_accepts_tag_ids_and_refuses_null() {
        let draft: ItemDraft =
            serde_json::from_value(json!({"name": "saw", "tag_ids": [2, 1]})).unwrap();
        assert_eq!(draft.tag_ids, vec![TagId(2), TagId(1)]);
        assert!(
            serde_json::from_value::<ItemDraft>(json!({"name": "saw", "tag_ids": null})).is_err()
        );
    }
}
