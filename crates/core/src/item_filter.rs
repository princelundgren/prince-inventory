use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    ArchivedFilter, EntityType, FieldDefinition, FieldKey, LocationId, TagId, ValidationError,
};

/// The most tags, and the most custom field values, one [`ItemFilter`] can ask for.
pub const MAX_FILTER_VALUES: usize = 20;

/// How multiple tag filters combine.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagMode {
    /// An item must have every listed tag.
    #[default]
    All,
    /// An item must have at least one of the listed tags.
    Any,
}

/// Which items a list or a search looks at: those that meet every part. The default leaves out
/// archived items and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemFilter {
    pub archived: ArchivedFilter,
    pub location: Option<LocationFilter>,
    /// Tags to match, combined according to [`Self::tag_mode`].
    pub tags: Vec<TagId>,
    /// How multiple [`Self::tags`] combine; defaults to [`TagMode::All`].
    pub tag_mode: TagMode,
    /// Custom field filters: values for the same key combine with OR, different keys with AND.
    pub fields: Vec<FieldFilter>,
}

impl ItemFilter {
    /// Fails if there are more than [`MAX_FILTER_VALUES`] tags or fields.
    pub fn check_size(&self) -> Result<(), ValidationError> {
        if self.tags.len().max(self.fields.len()) > MAX_FILTER_VALUES {
            return Err(ValidationError::TooManyFilterValues);
        }
        Ok(())
    }
}

impl From<ArchivedFilter> for ItemFilter {
    fn from(archived: ArchivedFilter) -> Self {
        Self {
            archived,
            ..Self::default()
        }
    }
}

/// Items in a location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocationFilter {
    pub id: LocationId,
    /// Whether items in the locations inside it count too.
    pub nested: bool,
}

/// Items whose custom field has a value, given as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldFilter {
    pub key: FieldKey,
    pub value: String,
}

impl FieldFilter {
    /// Reads `key=value`, where the first `=` ends the key.
    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        let (key, value) = raw
            .split_once('=')
            .ok_or(ValidationError::InvalidFieldFilter)?;
        Ok(Self {
            key: FieldKey::parse(key)?,
            value: value.to_owned(),
        })
    }

    /// The value to look for, read as the type of the item field among `definitions` that has the
    /// key; for a field that takes several choices, one of them.
    ///
    /// Fails without such a field, and for a value the field could not hold.
    pub fn wanted_value(&self, definitions: &[FieldDefinition]) -> Result<Value, ValidationError> {
        let definition = definitions
            .iter()
            .find(|definition| {
                definition.entity_type == EntityType::Item && definition.key == self.key
            })
            .ok_or_else(|| ValidationError::UnknownField {
                key: self.key.as_str().to_owned(),
            })?;
        let field = &definition.field;
        let wanted = field.field_type.read_value(&self.value);
        field.check_one_value(&self.key, &wanted)?;
        Ok(wanted)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{FieldDraft, FieldType};

    fn defined(entity_type: EntityType, key: &str, field: FieldDraft) -> FieldDefinition {
        FieldDefinition {
            entity_type,
            key: FieldKey::parse(key).unwrap(),
            field,
        }
    }

    #[test]
    fn a_field_filter_wants_one_value_the_item_field_can_hold() {
        let mut radio = FieldDraft::new("Radio", FieldType::Choice);
        radio.choices = vec!["Wi-Fi".to_owned(), "LoRa".to_owned()];
        radio.multi_choice = true;
        let weight = |field_type| FieldDraft::new("Weight", field_type);
        let definitions = [
            defined(EntityType::Location, "weight", weight(FieldType::Text)),
            defined(EntityType::Item, "weight", weight(FieldType::Float)),
            defined(EntityType::Item, "radio", radio),
            defined(EntityType::Location, "room", weight(FieldType::Text)),
        ];
        let wanted = |raw| FieldFilter::parse(raw).unwrap().wanted_value(&definitions);
        let refused = |key, expected| {
            Err(ValidationError::InvalidFieldValue {
                key: FieldKey::parse(key).unwrap(),
                expected,
            })
        };

        assert_eq!(wanted("weight=2.5"), Ok(json!(2.5)));
        assert_eq!(wanted("radio=LoRa"), Ok(json!("LoRa")));
        assert_eq!(wanted("weight=heavy"), refused("weight", "a number"));
        assert_eq!(
            wanted("radio=Zigbee"),
            refused("radio", "one of the field's choices")
        );
        assert_eq!(
            wanted("room=G1"),
            Err(ValidationError::UnknownField {
                key: "room".to_owned()
            })
        );
    }

    #[test]
    fn a_field_filter_ends_the_key_at_the_first_equals_sign() {
        let filter = FieldFilter::parse("datasheet=https://a.example/?id=1").unwrap();

        assert_eq!(filter.key.as_str(), "datasheet");
        assert_eq!(filter.value, "https://a.example/?id=1");
        assert_eq!(
            FieldFilter::parse("datasheet"),
            Err(ValidationError::InvalidFieldFilter)
        );
        assert!(FieldFilter::parse("=1").is_err());
    }

    #[test]
    fn a_filter_takes_a_limited_number_of_tags_and_fields() {
        let tags = |count| ItemFilter {
            tags: vec![TagId(1); count],
            ..ItemFilter::default()
        };
        let fields = |count| ItemFilter {
            fields: vec![FieldFilter::parse("a=1").unwrap(); count],
            ..ItemFilter::default()
        };

        for filter in [tags(MAX_FILTER_VALUES), fields(MAX_FILTER_VALUES)] {
            assert_eq!(filter.check_size(), Ok(()));
        }
        for filter in [tags(MAX_FILTER_VALUES + 1), fields(MAX_FILTER_VALUES + 1)] {
            assert_eq!(
                filter.check_size(),
                Err(ValidationError::TooManyFilterValues)
            );
        }
    }
}
