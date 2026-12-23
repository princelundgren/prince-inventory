use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ValidationError;

macro_rules! id_type {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub name: String,
    pub description: String,
    pub quantity: Quantity,
    pub location_id: Option<LocationId>,
    pub extra: Map<String, Value>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// The writable fields of an item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemDraft {
    pub name: String,
    pub description: String,
    pub quantity: Quantity,
    pub location_id: Option<LocationId>,
    pub extra: Map<String, Value>,
    pub archived: bool,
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
        }
    }
}

/// A stored location. Timestamps are UTC RFC 3339.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub id: LocationId,
    pub name: String,
    pub parent_id: Option<LocationId>,
    pub description: String,
    pub extra: Map<String, Value>,
    pub created_at: String,
    pub updated_at: String,
}

/// The writable fields of a location.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocationDraft {
    pub name: String,
    pub parent_id: Option<LocationId>,
    pub description: String,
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

/// A label on items; names are unique ignoring case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: TagId,
    pub name: String,
}
