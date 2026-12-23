//! Changes to stored records, read from JSON as RFC 7396 merge patches: a member left out stays
//! as it is, and `null` is taken only where it can clear or remove something.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::{Item, ItemDraft, Location, LocationDraft, LocationId, Quantity};

/// A change to an item. In `extra`, a `null` removes that key and keys left out are kept.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemPatch {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub name: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub description: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub quantity: Option<Quantity>,
    /// `null` takes the item out of its location.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub location_id: Option<Option<LocationId>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub extra: Option<Map<String, Value>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub archived: Option<bool>,
}

impl ItemPatch {
    /// Whether the patch changes nothing.
    pub fn is_empty(&self) -> bool {
        matches!(
            self,
            Self {
                name: None,
                description: None,
                quantity: None,
                location_id: None,
                extra,
                archived: None,
            } if extra.as_ref().is_none_or(Map::is_empty)
        )
    }

    /// The writable fields `item` has once patched.
    pub fn apply(&self, item: &Item) -> ItemDraft {
        ItemDraft {
            name: self.name.clone().unwrap_or_else(|| item.name.clone()),
            description: self
                .description
                .clone()
                .unwrap_or_else(|| item.description.clone()),
            quantity: self.quantity.unwrap_or(item.quantity),
            location_id: self.location_id.unwrap_or(item.location_id),
            extra: merged(&item.extra, self.extra.as_ref()),
            archived: self.archived.unwrap_or(item.archived),
        }
    }
}

/// A change to a location. In `extra`, a `null` removes that key and keys left out are kept.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationPatch {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub name: Option<String>,
    /// `null` moves the location to the top level.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent_id: Option<Option<LocationId>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub description: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub extra: Option<Map<String, Value>>,
}

impl LocationPatch {
    /// Whether the patch changes nothing.
    pub fn is_empty(&self) -> bool {
        matches!(
            self,
            Self {
                name: None,
                parent_id: None,
                description: None,
                extra,
            } if extra.as_ref().is_none_or(Map::is_empty)
        )
    }

    /// The writable fields `location` has once patched.
    pub fn apply(&self, location: &Location) -> LocationDraft {
        LocationDraft {
            name: self.name.clone().unwrap_or_else(|| location.name.clone()),
            parent_id: self.parent_id.unwrap_or(location.parent_id),
            description: self
                .description
                .clone()
                .unwrap_or_else(|| location.description.clone()),
            extra: merged(&location.extra, self.extra.as_ref()),
        }
    }
}

/// Reads a member that is there, so that `null` is an error unless `T` itself takes it.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn merged(stored: &Map<String, Value>, patch: Option<&Map<String, Value>>) -> Map<String, Value> {
    let mut merged = stored.clone();
    for (key, value) in patch.into_iter().flatten() {
        if value.is_null() {
            merged.remove(key);
        } else {
            merged.insert(key.clone(), value.clone());
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ItemId;

    fn stored() -> Item {
        Item {
            id: ItemId(1),
            name: "saw".to_owned(),
            description: "rusty".to_owned(),
            quantity: Quantity::ONE,
            location_id: Some(LocationId(2)),
            extra: json!({"a": 1, "b": 2}).as_object().unwrap().clone(),
            archived: true,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn patch(json: Value) -> Result<ItemPatch, serde_json::Error> {
        serde_json::from_value(json)
    }

    #[test]
    fn members_left_out_stay_as_they_are() {
        let patched = patch(json!({"name": "awl"})).unwrap().apply(&stored());

        assert_eq!(patched.name, "awl");
        assert_eq!(patched.description, "rusty");
        assert_eq!(patched.location_id, Some(LocationId(2)));
        assert_eq!(Value::Object(patched.extra), json!({"a": 1, "b": 2}));
        assert!(patched.archived);
    }

    #[test]
    fn null_clears_the_location_and_removes_one_extra_key() {
        let change = json!({"location_id": null, "extra": {"a": null, "c": 3}});

        let patched = patch(change.clone()).unwrap().apply(&stored());

        assert_eq!(patched.location_id, None);
        assert_eq!(Value::Object(patched.extra), json!({"b": 2, "c": 3}));
        assert_eq!(
            serde_json::to_value(patch(change.clone()).unwrap()).unwrap(),
            change
        );
    }

    #[test]
    fn null_elsewhere_and_unknown_members_are_refused() {
        for member in ["name", "description", "quantity", "extra", "archived"] {
            assert!(patch(json!({ member: null })).is_err(), "{member}");
        }
        assert!(patch(json!({"quantiy": 2})).is_err());
    }

    #[test]
    fn only_a_patch_that_names_no_change_is_empty() {
        for empty in [json!({}), json!({"extra": {}})] {
            assert!(patch(empty).unwrap().is_empty());
        }
        for change in [json!({"location_id": null}), json!({"extra": {"a": null}})] {
            assert!(!patch(change).unwrap().is_empty());
        }
    }

    #[test]
    fn a_location_patch_follows_the_same_rules() {
        let stored = Location {
            id: LocationId(2),
            name: "bin".to_owned(),
            parent_id: Some(LocationId(1)),
            description: "blue".to_owned(),
            extra: json!({"a": 1}).as_object().unwrap().clone(),
            created_at: String::new(),
            updated_at: String::new(),
        };
        let patch = |json| serde_json::from_value::<LocationPatch>(json);

        let kept = patch(json!({"name": "box"})).unwrap().apply(&stored);
        let cleared = patch(json!({"parent_id": null, "extra": {"a": null}}))
            .unwrap()
            .apply(&stored);

        assert_eq!(kept.parent_id, Some(LocationId(1)));
        assert_eq!(kept.description, "blue");
        assert_eq!(cleared.parent_id, None);
        assert!(cleared.extra.is_empty());
        for member in ["name", "description", "extra"] {
            assert!(patch(json!({ member: null })).is_err(), "{member}");
        }
        assert!(patch(json!({"parent": 1})).is_err());
        assert!(patch(json!({"extra": {}})).unwrap().is_empty());
        assert!(!patch(json!({"parent_id": null})).unwrap().is_empty());
    }
}
