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

/// A stored item. Timestamps are UTC RFC 3339.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub name: String,
    pub description: String,
    pub quantity: Quantity,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub location_id: Option<LocationId>,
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
    pub location_id: Option<LocationId>,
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
            location_id: None,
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
