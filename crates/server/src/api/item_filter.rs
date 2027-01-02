use prince_inventory_core::{
    ArchivedFilter, FieldFilter, ItemFilter, LocationFilter, LocationId, Quantity, TagId, TagMode,
    ValidationError,
};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::given;

/// The `key=value` texts of the custom field parameters.
pub(super) struct FieldParameters<'a> {
    pub equal: &'a [String],
    pub min: &'a [String],
    pub max: &'a [String],
}

/// The parameters on the item's own properties.
#[derive(Default)]
pub(super) struct PropertyParameters<'a> {
    pub name: Option<&'a str>,
    pub quantity_min: Option<i64>,
    pub quantity_max: Option<i64>,
    pub created_from: Option<&'a str>,
    pub created_before: Option<&'a str>,
    pub updated_from: Option<&'a str>,
    pub updated_before: Option<&'a str>,
}

/// The words and filters that narrow the items an aggregate is taken over.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct MatchingItemsQuery {
    /// Words an item must all have, each matching from the start of a word
    #[serde(default, deserialize_with = "given")]
    pub q: Option<String>,
    /// Whether archived items count
    #[serde(default)]
    #[param(inline)]
    archived: ArchivedFilter,
    /// Only items in this location
    #[serde(default, deserialize_with = "given")]
    location: Option<i64>,
    /// With `location`: whether items in the locations inside it count too
    #[serde(default, deserialize_with = "given")]
    nested: Option<bool>,
    /// Only items with this tag; combined according to `tag_mode`
    #[serde(default)]
    tag: Vec<i64>,
    /// How repeated `tag` parameters combine: `all` (default) or `any`
    #[serde(default)]
    #[param(inline)]
    tag_mode: TagMode,
    /// Only items whose custom field has this value, or has it among its choices, as `key=value`;
    /// repeated values for the same key combine with OR, different keys with AND
    #[serde(default)]
    field: Vec<String>,
    /// Only items whose number or date custom field is at least this, as `key=number` or
    /// `key=2027-01-31`; an item must meet every bound
    #[serde(default)]
    field_min: Vec<String>,
    /// Only items whose number or date custom field is at most this, as `key=number` or
    /// `key=2027-01-31`; an item must meet every bound
    #[serde(default)]
    field_max: Vec<String>,
    /// Only items with this in their name, ignoring case
    #[serde(default, deserialize_with = "given")]
    name: Option<String>,
    /// Only items with at least this quantity
    #[serde(default, deserialize_with = "given")]
    quantity_min: Option<i64>,
    /// Only items with at most this quantity
    #[serde(default, deserialize_with = "given")]
    quantity_max: Option<i64>,
    /// Only items added at or after this time, as `2027-01-31T00:00:00Z` or with an offset
    #[serde(default, deserialize_with = "given")]
    created_from: Option<String>,
    /// Only items added before this time
    #[serde(default, deserialize_with = "given")]
    created_before: Option<String>,
    /// Only items changed at or after this time
    #[serde(default, deserialize_with = "given")]
    updated_from: Option<String>,
    /// Only items changed before this time
    #[serde(default, deserialize_with = "given")]
    updated_before: Option<String>,
}

impl MatchingItemsQuery {
    pub(super) fn filter(&self) -> Result<ItemFilter, ValidationError> {
        item_filter(
            self.archived,
            self.location,
            self.nested,
            &self.tag,
            self.tag_mode,
            FieldParameters {
                equal: &self.field,
                min: &self.field_min,
                max: &self.field_max,
            },
            PropertyParameters {
                name: self.name.as_deref(),
                quantity_min: self.quantity_min,
                quantity_max: self.quantity_max,
                created_from: self.created_from.as_deref(),
                created_before: self.created_before.as_deref(),
                updated_from: self.updated_from.as_deref(),
                updated_before: self.updated_before.as_deref(),
            },
        )
    }
}

/// The filter that the query parameters of an item list, search, field values or tag counts ask for.
pub(super) fn item_filter(
    archived: ArchivedFilter,
    location: Option<i64>,
    nested: Option<bool>,
    tags: &[i64],
    tag_mode: TagMode,
    fields: FieldParameters<'_>,
    properties: PropertyParameters<'_>,
) -> Result<ItemFilter, ValidationError> {
    let location = match (location, nested) {
        (Some(id), nested) => Some(LocationFilter {
            id: LocationId(id),
            nested: nested.unwrap_or(false),
        }),
        (None, None) => None,
        (None, Some(_)) => return Err(ValidationError::NestedWithoutLocation),
    };
    Ok(ItemFilter {
        archived,
        location,
        tags: tags.iter().copied().map(TagId).collect(),
        tag_mode,
        fields: parse(fields.equal)?,
        field_min: parse(fields.min)?,
        field_max: parse(fields.max)?,
        name: properties.name.map(str::to_owned),
        quantity_min: properties.quantity_min.map(Quantity::new).transpose()?,
        quantity_max: properties.quantity_max.map(Quantity::new).transpose()?,
        created_from: properties.created_from.map(str::to_owned),
        created_before: properties.created_before.map(str::to_owned),
        updated_from: properties.updated_from.map(str::to_owned),
        updated_before: properties.updated_before.map(str::to_owned),
    })
}

fn parse(raw: &[String]) -> Result<Vec<FieldFilter>, ValidationError> {
    raw.iter().map(|raw| FieldFilter::parse(raw)).collect()
}
