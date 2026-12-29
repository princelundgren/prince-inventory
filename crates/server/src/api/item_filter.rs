use prince_inventory_core::{
    ArchivedFilter, FieldFilter, ItemFilter, LocationFilter, LocationId, TagId, TagMode,
    ValidationError,
};

/// The filter that the query parameters of an item list, search, field values or tag counts ask for.
pub(super) fn item_filter(
    archived: ArchivedFilter,
    location: Option<i64>,
    nested: Option<bool>,
    tags: &[i64],
    tag_mode: TagMode,
    fields: &[String],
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
        fields: fields
            .iter()
            .map(|raw| FieldFilter::parse(raw))
            .collect::<Result<_, _>>()?,
    })
}
