//! The tools a `read` key may use. None of them changes anything.

use prince_inventory_core::{
    ArchivedFilter, Comment, CommentTarget, EntityType, FieldDefinition, Item, ItemId, LocationId,
    LocationNode, MAX_FILTER_VALUES, MAX_SEARCH_QUERY_LEN, Page, PageRequest, Quantity, Tag,
    TagMode,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::super::item_filter::{FieldParameters, PropertyParameters, item_filter};
use super::Mcp;
use super::answer::{Answer, Args, Reply};
use crate::service::{ItemDetails, LocationDetails};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NoArguments {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct IdArguments {
    /// The ID of the record
    id: i64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PageArguments {
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many tags to skip
    offset: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FieldArguments {
    /// Whether to list the fields of items or of locations
    #[schemars(with = "String", extend("enum" = ["item", "location"]))]
    entity_type: EntityType,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommentListArguments {
    /// Whether the comments belong to an item or a location
    #[schemars(with = "String", extend("enum" = ["item", "location"]))]
    entity_type: EntityType,
    /// The ID of the item or location
    entity_id: i64,
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many comments to skip
    offset: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchArguments {
    /// Words an item must all have, in its name, description, tags, custom fields or comments, each
    /// matching from the start of a word. Forms of a word are not matched, so search for the singular,
    /// or the start of the word, before saying that an item is not there. Leave out to list the
    /// newest items first
    #[serde(default)]
    #[schemars(length(max = MAX_SEARCH_QUERY_LEN))]
    query: String,
    /// Page size from 1 to 200; 50 if left out
    limit: Option<i64>,
    /// How many items to skip
    offset: Option<i64>,
    /// Whether to leave archived items out (the default), include them or find only them
    #[serde(default)]
    #[schemars(with = "String", extend("enum" = ["exclude", "include", "only"]))]
    archived: ArchivedFilter,
    /// Only items in the location with this ID
    location_id: Option<i64>,
    /// With location_id: whether items in the locations inside it count too
    nested: Option<bool>,
    /// Only items with every one of these tag IDs
    #[serde(default)]
    #[schemars(length(max = MAX_FILTER_VALUES))]
    tag_ids: Vec<i64>,
    /// Only items whose custom fields match these, each as key=value; values for the same key
    /// combine with OR, different keys with AND
    #[serde(default)]
    #[schemars(length(max = MAX_FILTER_VALUES))]
    fields: Vec<String>,
    /// Only items whose number or date custom field is at least this, each as key=number or
    /// key=2027-01-31; an item must meet every bound
    #[serde(default)]
    #[schemars(length(max = MAX_FILTER_VALUES))]
    field_min: Vec<String>,
    /// Only items whose number or date custom field is at most this, each as key=number or
    /// key=2027-01-31
    #[serde(default)]
    #[schemars(length(max = MAX_FILTER_VALUES))]
    field_max: Vec<String>,
    /// Only items with this in their name, ignoring case
    #[schemars(length(max = MAX_SEARCH_QUERY_LEN))]
    name: Option<String>,
    /// Only items with at least this quantity
    quantity_min: Option<i64>,
    /// Only items with at most this quantity
    quantity_max: Option<i64>,
    /// Only items added at or after this time, as 2027-01-31T00:00:00Z or with an offset
    created_from: Option<String>,
    /// Only items added before this time
    created_before: Option<String>,
    /// Only items changed at or after this time
    updated_from: Option<String>,
    /// Only items changed before this time
    updated_before: Option<String>,
}

/// An item as a search finds it, without the parts that can be long.
#[derive(Serialize)]
struct FoundItem {
    id: ItemId,
    name: String,
    quantity: Quantity,
    location_id: Option<LocationId>,
    archived: bool,
}

impl From<Item> for FoundItem {
    fn from(item: Item) -> Self {
        Self {
            id: item.id,
            name: item.name,
            quantity: item.quantity,
            location_id: item.location_id,
            archived: item.archived,
        }
    }
}

#[tool_router(router = read_tools, vis = "pub(super)")]
impl Mcp {
    #[tool(
        description = "Find items by words, name, location, tag, custom field, quantity, date \
                       or whether archived, best match first, or list them. Answers one page and the total; get_item \
                       has an item's description and custom fields, and list_comments its \
                       comments, where a word may have matched",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn search_items(
        &self,
        Parameters(arguments): Parameters<Args<SearchArguments>>,
    ) -> Answer<Page<FoundItem>> {
        let arguments = arguments.read()?;
        let page = PageRequest::new(arguments.limit, arguments.offset)?;
        let filter = item_filter(
            arguments.archived,
            arguments.location_id,
            arguments.nested,
            &arguments.tag_ids,
            TagMode::All,
            FieldParameters {
                equal: &arguments.fields,
                min: &arguments.field_min,
                max: &arguments.field_max,
            },
            PropertyParameters {
                name: arguments.name.as_deref(),
                quantity_min: arguments.quantity_min,
                quantity_max: arguments.quantity_max,
                created_from: arguments.created_from.as_deref(),
                created_before: arguments.created_before.as_deref(),
                updated_from: arguments.updated_from.as_deref(),
                updated_before: arguments.updated_before.as_deref(),
            },
        )?;
        let found = if arguments.query.trim().is_empty() {
            self.service.list_items(&filter, page).await?
        } else {
            let query = &arguments.query;
            self.service.search_items(query, &filter, page).await?
        };
        Ok(Reply(Page {
            items: found.items.into_iter().map(FoundItem::from).collect(),
            total: found.total,
            limit: found.limit,
            offset: found.offset,
        }))
    }

    #[tool(
        description = "One item: its full record, the names of its location and the locations \
                       around it, top level first, its tags and the names of its files",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_item(
        &self,
        Parameters(arguments): Parameters<Args<IdArguments>>,
    ) -> Answer<ItemDetails> {
        let id = ItemId(arguments.read()?.id);
        Ok(Reply(self.service.item_details(id).await?))
    }

    #[tool(
        description = "One location: its full record, the names from the top level down to it \
                       and the names of its files",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn get_location(
        &self,
        Parameters(arguments): Parameters<Args<IdArguments>>,
    ) -> Answer<LocationDetails> {
        let id = LocationId(arguments.read()?.id);
        Ok(Reply(self.service.location_details(id).await?))
    }

    #[tool(
        description = "Every location as a tree, top level first, with only IDs and names",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_locations(
        &self,
        Parameters(arguments): Parameters<Args<NoArguments>>,
    ) -> Answer<Vec<LocationNode>> {
        arguments.read()?;
        Ok(Reply(self.service.location_tree().await?))
    }

    #[tool(
        description = "One page of the tags, by name, with their IDs and the total",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_tags(
        &self,
        Parameters(arguments): Parameters<Args<PageArguments>>,
    ) -> Answer<Page<Tag>> {
        let arguments = arguments.read()?;
        let page = PageRequest::new(arguments.limit, arguments.offset)?;
        Ok(Reply(self.service.list_tags(page).await?))
    }

    #[tool(
        description = "The custom fields of items or locations: each one's key, type, unit and \
                       choices, which say what values it takes",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_fields(
        &self,
        Parameters(arguments): Parameters<Args<FieldArguments>>,
    ) -> Answer<Vec<FieldDefinition>> {
        let arguments = arguments.read()?;
        Ok(Reply(
            self.service.list_fields(arguments.entity_type).await?,
        ))
    }

    #[tool(
        description = "One page of the comments on an item or a location, oldest first, with \
                       their IDs, timestamps and the total",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn list_comments(
        &self,
        Parameters(arguments): Parameters<Args<CommentListArguments>>,
    ) -> Answer<Page<Comment>> {
        let arguments = arguments.read()?;
        let page = PageRequest::new(arguments.limit, arguments.offset)?;
        let target = CommentTarget::new(arguments.entity_type, arguments.entity_id);
        Ok(Reply(self.service.list_comments(target, page).await?))
    }
}
