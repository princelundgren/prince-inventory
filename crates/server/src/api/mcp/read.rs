//! The tools a `read` key may use. None of them changes anything.

use prince_inventory_core::{
    EntityType, FieldDefinition, ItemId, LocationId, LocationNode, Page, PageRequest, Tag,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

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

#[tool_router(router = read_tools, vis = "pub(super)")]
impl Mcp {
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
}
