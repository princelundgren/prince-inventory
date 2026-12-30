//! Changes to stored records, read from JSON as RFC 7396 merge patches: a member left out stays
//! as it is, and `null` is taken only where it can clear or remove something.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::{
    AttachmentId, Item, ItemDraft, Location, LocationDraft, LocationId, PictureId, Quantity, TagId,
    ValidationError,
};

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
    /// `null` removes the item's drawing. A name also clears `picture_attachment_id`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub picture: Option<Option<PictureId>>,
    /// An inline image attached to this item, which also clears `picture`; `null` removes the
    /// choice.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub picture_attachment_id: Option<Option<AttachmentId>>,
    /// Replaces the item's tags.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub tag_ids: Option<Vec<TagId>>,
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
                picture: None,
                picture_attachment_id: None,
                tag_ids: None,
            } if extra.as_ref().is_none_or(Map::is_empty)
        )
    }

    /// The writable fields `item` has once patched. Because [`Item`] does not carry its tags,
    /// `tag_ids` is empty when this patch omits it.
    ///
    /// Fails if the patch sets both `picture` and `picture_attachment_id`.
    pub fn apply(&self, item: &Item) -> Result<ItemDraft, ValidationError> {
        let drawing = self.picture.as_ref().and_then(Option::as_ref);
        let upload = self.picture_attachment_id.flatten();
        if drawing.is_some() && upload.is_some() {
            return Err(ValidationError::TwoPictures);
        }
        Ok(ItemDraft {
            name: self.name.clone().unwrap_or_else(|| item.name.clone()),
            description: self
                .description
                .clone()
                .unwrap_or_else(|| item.description.clone()),
            quantity: self.quantity.unwrap_or(item.quantity),
            location_id: self.location_id.unwrap_or(item.location_id),
            extra: merged(&item.extra, self.extra.as_ref()),
            archived: self.archived.unwrap_or(item.archived),
            picture: match &self.picture {
                Some(picture) => picture.clone(),
                None => item.picture.clone().filter(|_| upload.is_none()),
            },
            picture_attachment_id: self
                .picture_attachment_id
                .unwrap_or_else(|| item.picture_attachment_id.filter(|_| drawing.is_none())),
            tag_ids: self.tag_ids.clone().unwrap_or_default(),
        })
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
            picture: Some(PictureId::parse("saw").unwrap()),
            picture_attachment_id: None,
            primary_image_id: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn patch(json: Value) -> Result<ItemPatch, serde_json::Error> {
        serde_json::from_value(json)
    }

    #[test]
    fn members_left_out_stay_as_they_are() {
        let patched = patch(json!({"name": "awl"}))
            .unwrap()
            .apply(&stored())
            .unwrap();

        assert_eq!(patched.name, "awl");
        assert_eq!(patched.description, "rusty");
        assert_eq!(patched.location_id, Some(LocationId(2)));
        assert_eq!(Value::Object(patched.extra), json!({"a": 1, "b": 2}));
        assert!(patched.archived);
    }

    #[test]
    fn null_clears_the_location_and_removes_one_extra_key() {
        let change = json!({"location_id": null, "extra": {"a": null, "c": 3}});

        let patched = patch(change.clone()).unwrap().apply(&stored()).unwrap();

        assert_eq!(patched.location_id, None);
        assert_eq!(Value::Object(patched.extra), json!({"b": 2, "c": 3}));
        assert_eq!(
            serde_json::to_value(patch(change.clone()).unwrap()).unwrap(),
            change
        );
    }

    #[test]
    fn a_picture_is_kept_set_or_cleared() {
        let picture = |change| patch(change).unwrap().apply(&stored()).unwrap().picture;

        assert_eq!(picture(json!({})), stored().picture);
        assert_eq!(
            picture(json!({"picture": "awl"})),
            Some(PictureId::parse("awl").unwrap())
        );
        assert_eq!(picture(json!({"picture": null})), None);
        assert!(patch(json!({"picture": "An awl"})).is_err());
    }

    #[test]
    fn a_drawing_and_an_upload_clear_each_other_and_null_clears_only_its_own() {
        let mut chosen = stored();
        chosen.picture = None;
        chosen.picture_attachment_id = Some(AttachmentId(7));
        let pictures = |item: &Item, change| {
            let draft = patch(change).unwrap().apply(item).unwrap();
            (draft.picture.map(String::from), draft.picture_attachment_id)
        };
        let saw = Some("saw".to_owned());
        let upload = Some(AttachmentId(7));

        for (item, change, expected) in [
            (
                &stored(),
                json!({"picture_attachment_id": 7}),
                (None, upload),
            ),
            (&chosen, json!({"picture": "saw"}), (saw.clone(), None)),
            (&chosen, json!({"picture": null}), (None, upload)),
            (
                &stored(),
                json!({"picture_attachment_id": null}),
                (saw.clone(), None),
            ),
            (&chosen, json!({"name": "awl"}), (None, upload)),
            (
                &chosen,
                json!({"picture": "saw", "picture_attachment_id": null}),
                (saw.clone(), None),
            ),
        ] {
            assert_eq!(pictures(item, change.clone()), expected, "{change}");
        }
        let both = patch(json!({"picture": "saw", "picture_attachment_id": 7})).unwrap();
        assert_eq!(both.apply(&stored()), Err(ValidationError::TwoPictures));
    }

    #[test]
    fn null_elsewhere_and_unknown_members_are_refused() {
        for member in [
            "name",
            "description",
            "quantity",
            "extra",
            "archived",
            "tag_ids",
        ] {
            assert!(patch(json!({ member: null })).is_err(), "{member}");
        }
        assert!(patch(json!({"quantiy": 2})).is_err());
    }

    #[test]
    fn only_a_patch_that_names_no_change_is_empty() {
        for empty in [json!({}), json!({"extra": {}})] {
            assert!(patch(empty).unwrap().is_empty());
        }
        for change in [
            json!({"location_id": null}),
            json!({"extra": {"a": null}}),
            json!({"tag_ids": []}),
            json!({"tag_ids": [1]}),
            json!({"picture": null}),
            json!({"picture_attachment_id": null}),
        ] {
            assert!(!patch(change).unwrap().is_empty());
        }
    }

    #[test]
    fn tag_ids_round_trip_and_omit_when_absent() {
        let with_tags = patch(json!({"tag_ids": [3, 1]})).unwrap();
        assert_eq!(with_tags.tag_ids, Some(vec![TagId(3), TagId(1)]));
        assert_eq!(
            serde_json::to_value(&with_tags).unwrap(),
            json!({"tag_ids": [3, 1]})
        );
        assert_eq!(
            with_tags.apply(&stored()).unwrap().tag_ids,
            vec![TagId(3), TagId(1)]
        );

        let cleared = patch(json!({"tag_ids": []})).unwrap();
        assert_eq!(cleared.tag_ids, Some(Vec::new()));
        assert_eq!(
            serde_json::to_value(&cleared).unwrap(),
            json!({"tag_ids": []})
        );

        let absent = patch(json!({"name": "awl"})).unwrap();
        assert_eq!(absent.tag_ids, None);
        assert_eq!(
            serde_json::to_value(&absent).unwrap(),
            json!({"name": "awl"})
        );
    }

    #[test]
    fn a_location_patch_follows_the_same_rules() {
        let stored = Location {
            id: LocationId(2),
            name: "bin".to_owned(),
            parent_id: Some(LocationId(1)),
            description: "blue".to_owned(),
            extra: json!({"a": 1}).as_object().unwrap().clone(),
            primary_image_id: None,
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
