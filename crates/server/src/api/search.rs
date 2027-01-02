use axum::Json;
use axum::extract::State;
use prince_inventory_core::{ArchivedFilter, Item, Page, PageRequest, TagMode};
use serde::Deserialize;
use utoipa::IntoParams;

use super::extract::{FormQuery, given};
use super::item_filter::{FieldParameters, PropertyParameters, item_filter};
use super::problem::{ApiError, Problems};
use crate::service::Service;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct SearchQuery {
    /// Words an item must all have, each matching from the start of a word
    q: String,
    /// Page size from 1 to 200; 50 if left out
    #[serde(default, deserialize_with = "given")]
    limit: Option<i64>,
    /// How many records to skip
    #[serde(default, deserialize_with = "given")]
    offset: Option<i64>,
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

/// Search items, best match first
#[utoipa::path(
    get,
    path = "/search",
    params(SearchQuery),
    responses((status = 200, description = "One page of matches", body = Page<Item>), Problems)
)]
pub(super) async fn search_items(
    State(service): State<Service>,
    FormQuery(query): FormQuery<SearchQuery>,
) -> Result<Json<Page<Item>>, ApiError> {
    let page = PageRequest::new(query.limit, query.offset)?;
    let filter = item_filter(
        query.archived,
        query.location,
        query.nested,
        &query.tag,
        query.tag_mode,
        FieldParameters {
            equal: &query.field,
            min: &query.field_min,
            max: &query.field_max,
        },
        PropertyParameters {
            name: query.name.as_deref(),
            quantity_min: query.quantity_min,
            quantity_max: query.quantity_max,
            created_from: query.created_from.as_deref(),
            created_before: query.created_before.as_deref(),
            updated_from: query.updated_from.as_deref(),
            updated_before: query.updated_before.as_deref(),
        },
    )?;
    let items = service.search_items(&query.q, &filter, page).await?;
    Ok(Json(items))
}
