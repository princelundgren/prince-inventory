use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::field::is_date;
use crate::{
    ArchivedFilter, EntityType, FieldDefinition, FieldKey, FieldType, LocationId,
    MAX_FIELDS_PER_ENTITY, MAX_SEARCH_QUERY_LEN, Quantity, TagId, ValidationError,
};

/// The most tags, custom field values, lower bounds and upper bounds, each counted on its own, one
/// [`ItemFilter`] can ask for.
pub const MAX_FILTER_VALUES: usize = 20;
/// The most item-list filters that can be buttons: one for each item field, tags, archived, name,
/// location, quantity and the two dates.
pub const MAX_FILTER_BUTTONS: usize = MAX_FIELDS_PER_ENTITY + 7;

/// A filter of the item list that can be a button, as `tag`, `archived`, `name`, `location`,
/// `quantity`, `created`, `updated` or `field:<key>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum FilterButton {
    Tag,
    Archived,
    Name,
    Location,
    Quantity,
    Created,
    Updated,
    /// A custom field, which need not exist.
    Field(FieldKey),
}

impl TryFrom<String> for FilterButton {
    type Error = ValidationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "tag" => Ok(Self::Tag),
            "archived" => Ok(Self::Archived),
            "name" => Ok(Self::Name),
            "location" => Ok(Self::Location),
            "quantity" => Ok(Self::Quantity),
            "created" => Ok(Self::Created),
            "updated" => Ok(Self::Updated),
            other => {
                let key = other
                    .strip_prefix("field:")
                    .ok_or(ValidationError::InvalidFilterButton)?;
                Ok(Self::Field(FieldKey::parse(key)?))
            }
        }
    }
}

impl From<FilterButton> for String {
    fn from(button: FilterButton) -> Self {
        match button {
            FilterButton::Tag => "tag".to_owned(),
            FilterButton::Archived => "archived".to_owned(),
            FilterButton::Name => "name".to_owned(),
            FilterButton::Location => "location".to_owned(),
            FilterButton::Quantity => "quantity".to_owned(),
            FilterButton::Created => "created".to_owned(),
            FilterButton::Updated => "updated".to_owned(),
            FilterButton::Field(key) => format!("field:{}", key.as_str()),
        }
    }
}

/// A person's choice of the item-list filters that are buttons. Read from JSON, an unknown member
/// is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterButtons {
    /// `tag`, `archived`, `name`, `location`, `quantity`, `created`, `updated` or `field:<key>`, in the order of the buttons; null for the default, empty
    /// for no buttons.
    #[serde(deserialize_with = "Option::deserialize")]
    #[cfg_attr(feature = "openapi", schema(value_type = Option<Vec<String>>, required = true))]
    pub filters: Option<Vec<FilterButton>>,
}

impl FilterButtons {
    /// Fails for more than [`MAX_FILTER_BUTTONS`] filters, or for one given twice.
    pub fn check(&self) -> Result<(), ValidationError> {
        let filters = self.filters.as_deref().unwrap_or_default();
        if filters.len() > MAX_FILTER_BUTTONS {
            return Err(ValidationError::TooManyFilterButtons);
        }
        let mut seen = HashSet::new();
        if !filters.iter().all(|filter| seen.insert(filter)) {
            return Err(ValidationError::DuplicateFilterButton);
        }
        Ok(())
    }
}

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
    /// Inclusive lower bounds on number and date fields; an item must meet each.
    pub field_min: Vec<FieldFilter>,
    /// Inclusive upper bounds on number and date fields; an item must meet each.
    pub field_max: Vec<FieldFilter>,
    /// Any part of the name, ignoring case; blank is no filter.
    pub name: Option<String>,
    /// Inclusive bounds on the quantity.
    pub quantity_min: Option<Quantity>,
    pub quantity_max: Option<Quantity>,
    /// When the item was added, as RFC 3339 timestamps: from the first, up to but not the second.
    pub created_from: Option<String>,
    pub created_before: Option<String>,
    /// When the item last changed, bounded as [`Self::created_from`] is.
    pub updated_from: Option<String>,
    pub updated_before: Option<String>,
}

impl ItemFilter {
    /// Fails if there are more than [`MAX_FILTER_VALUES`] tags, fields, minimums or maximums, or
    /// for a name longer than [`MAX_SEARCH_QUERY_LEN`] characters.
    pub fn check_size(&self) -> Result<(), ValidationError> {
        let sizes = [
            self.tags.len(),
            self.fields.len(),
            self.field_min.len(),
            self.field_max.len(),
        ];
        if sizes.into_iter().any(|size| size > MAX_FILTER_VALUES) {
            return Err(ValidationError::TooManyFilterValues);
        }
        let name_len = self.name.as_deref().map_or(0, |name| name.chars().count());
        if name_len > MAX_SEARCH_QUERY_LEN {
            return Err(ValidationError::NameTooLong {
                max: MAX_SEARCH_QUERY_LEN,
                actual: name_len,
            });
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

/// A custom field and, as text, a value it is to have or a bound on it.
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
        let field = &self.definition(definitions)?.field;
        let wanted = field.field_type.read_value(&self.value);
        field.check_one_value(&self.key, &wanted)?;
        Ok(wanted)
    }

    /// The value, read as a bound on the item field among `definitions` that has the key: a
    /// number for an integer or float field, a day for a date field. An integer field takes a
    /// fractional bound too.
    ///
    /// Fails without such a field, for a field of another type and for a value that is not a
    /// finite number or a calendar date.
    pub fn bound(&self, definitions: &[FieldDefinition]) -> Result<Value, ValidationError> {
        let (bound, expected) = match self.definition(definitions)?.field.field_type {
            FieldType::Integer | FieldType::Float => {
                let number = FieldType::Float.read_value(&self.value);
                (number.is_number().then_some(number), "a number")
            }
            FieldType::Date => {
                let day = is_date(&self.value).then(|| Value::from(self.value.as_str()));
                (day, "a calendar date as YYYY-MM-DD")
            }
            _ => {
                return Err(ValidationError::NotARangeField {
                    key: self.key.clone(),
                });
            }
        };
        bound.ok_or_else(|| ValidationError::InvalidFieldValue {
            key: self.key.clone(),
            expected,
        })
    }

    fn definition<'a>(
        &self,
        definitions: &'a [FieldDefinition],
    ) -> Result<&'a FieldDefinition, ValidationError> {
        definitions
            .iter()
            .find(|definition| {
                definition.entity_type == EntityType::Item && definition.key == self.key
            })
            .ok_or_else(|| ValidationError::UnknownField {
                key: self.key.as_str().to_owned(),
            })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::FieldDraft;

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
    fn a_bound_is_a_number_on_a_number_field_or_a_day_on_a_date_field() {
        let definitions = [
            ("volts", FieldType::Integer),
            ("weight", FieldType::Float),
            ("note", FieldType::Text),
            ("bought", FieldType::Date),
        ]
        .map(|(key, field_type)| defined(EntityType::Item, key, FieldDraft::new(key, field_type)));
        let bound = |raw| FieldFilter::parse(raw).unwrap().bound(&definitions);

        assert_eq!(bound("volts=1.5"), Ok(json!(1.5)));
        assert_eq!(
            bound("weight=9007199254740993"),
            Ok(json!(9_007_199_254_740_993_i64))
        );
        for raw in [
            "volts=",
            "volts=many",
            "weight=inf",
            "weight=NaN",
            "weight=1e400",
        ] {
            assert!(
                matches!(bound(raw), Err(ValidationError::InvalidFieldValue { .. })),
                "{raw}"
            );
        }
        assert_eq!(bound("bought=2027-01-31"), Ok(json!("2027-01-31")));
        for raw in [
            "bought=",
            "bought=2027",
            "bought=2027-02-31",
            "bought=20270131",
        ] {
            assert!(
                matches!(bound(raw), Err(ValidationError::InvalidFieldValue { .. })),
                "{raw}"
            );
        }
        assert_eq!(
            bound("note=1"),
            Err(ValidationError::NotARangeField {
                key: FieldKey::parse("note").unwrap()
            })
        );
        assert_eq!(
            bound("colour=1"),
            Err(ValidationError::UnknownField {
                key: "colour".to_owned()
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
    fn a_filter_takes_a_limited_number_of_tags_fields_and_bounds() {
        type Part = fn(usize) -> ItemFilter;
        let tags: Part = |count| ItemFilter {
            tags: vec![TagId(1); count],
            ..ItemFilter::default()
        };
        let fields = |count| ItemFilter {
            fields: vec![FieldFilter::parse("a=1").unwrap(); count],
            ..ItemFilter::default()
        };

        let minimums = |count| ItemFilter {
            field_min: vec![FieldFilter::parse("a=1").unwrap(); count],
            ..ItemFilter::default()
        };
        let maximums = |count| ItemFilter {
            field_max: vec![FieldFilter::parse("a=1").unwrap(); count],
            ..ItemFilter::default()
        };
        let parts = [tags, fields, minimums, maximums];

        for filter in parts.map(|part| part(MAX_FILTER_VALUES)) {
            assert_eq!(filter.check_size(), Ok(()));
        }
        for filter in parts.map(|part| part(MAX_FILTER_VALUES + 1)) {
            assert_eq!(
                filter.check_size(),
                Err(ValidationError::TooManyFilterValues)
            );
        }
    }
}
