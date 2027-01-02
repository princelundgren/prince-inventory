use prince_inventory_core::{
    ArchivedFilter, FieldFilter, ItemFilter, LocationFilter, LocationId, Quantity, TagId, TagMode,
    ValidationError,
};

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
