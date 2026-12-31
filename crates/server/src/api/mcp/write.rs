//! The tools that need a `write` key. None of them deletes anything.

use axum::http::StatusCode;
use axum::http::request::Parts;
use prince_inventory_core::{
    Comment, CommentId, CommentTarget, EntityType, Item, ItemDraft, ItemId, ItemPatch, Location,
    LocationDraft, LocationId, LocationPatch, Quantity, Tag, TagId,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::Extensions;
use rmcp::{tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value};

use super::super::extract::given;
use super::super::gate::credential;
use super::super::problem::ApiError;
use super::Mcp;
use super::answer::{Answer, Args, Reply};

/// How many tags one call may add, and how many it may remove.
const MAX_TAGS_PER_EDIT: usize = 100;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewTag {
    /// No other tag may have it, in any letter case
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewComment {
    /// Whether the comment belongs to an item or a location
    #[schemars(with = "String", extend("enum" = ["item", "location"]))]
    entity_type: EntityType,
    /// The ID of the item or location
    entity_id: i64,
    /// The text of the comment
    body: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CommentChange {
    /// The ID of the comment
    id: i64,
    /// The new text of the comment
    body: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TagChange {
    item_id: i64,
    /// IDs of the tags to put on the item
    #[serde(default)]
    #[schemars(length(max = MAX_TAGS_PER_EDIT))]
    add: Vec<i64>,
    /// IDs of the tags to take off the item
    #[serde(default)]
    #[schemars(length(max = MAX_TAGS_PER_EDIT))]
    remove: Vec<i64>,
}

impl TagChange {
    fn checked(self) -> Result<Self, ApiError> {
        let refuse =
            |detail: String| Err(ApiError::rejected(StatusCode::UNPROCESSABLE_ENTITY, detail));
        if self.add.len().max(self.remove.len()) > MAX_TAGS_PER_EDIT {
            return refuse(format!(
                "add and remove take at most {MAX_TAGS_PER_EDIT} tags each"
            ));
        }
        if let Some(both) = self.add.iter().find(|tag| self.remove.contains(tag)) {
            return refuse(format!("tag {both} is both in add and in remove"));
        }
        Ok(self)
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewItem {
    name: String,
    #[serde(default)]
    description: String,
    /// How many there are, 0 or more; 1 if left out
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "i64", range(min = 0))]
    quantity: Option<Quantity>,
    /// The ID of the location it is in
    location_id: Option<i64>,
    /// Custom field values by key; list_fields says which there are. One left out gets its default
    #[serde(default)]
    extra: Map<String, Value>,
    #[serde(default)]
    archived: bool,
}

/// A merge patch of an item: a member left out stays as it is.
// `skip_serializing_if` keeps a default of null, which most members refuse, out of the schema.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ItemChange {
    /// The ID of the item
    id: i64,
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    name: Option<String>,
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    description: Option<String>,
    /// How many there are now, 0 or more; not a number to add or take away
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "i64", range(min = 0))]
    quantity: Option<Quantity>,
    /// Moves the item to the location with this ID; null takes it out of its location
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Option<i64>")]
    location_id: Option<Option<i64>>,
    /// Custom field values to set, by key; a key set to null is removed, and keys left out stay
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Map<String, Value>")]
    extra: Option<Map<String, Value>>,
    /// true archives the item and false brings it back
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "bool")]
    archived: Option<bool>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewLocation {
    name: String,
    /// The ID of the location it is in; left out, it is at the top level
    parent_id: Option<i64>,
    #[serde(default)]
    description: String,
    /// Custom field values by key; list_fields says which there are. One left out gets its default
    #[serde(default)]
    extra: Map<String, Value>,
}

/// A merge patch of a location: a member left out stays as it is.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LocationChange {
    /// The ID of the location
    id: i64,
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    name: Option<String>,
    /// Moves the location into the one with this ID; null moves it to the top level
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Option<i64>")]
    parent_id: Option<Option<i64>>,
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    description: Option<String>,
    /// Custom field values to set, by key; a key set to null is removed, and keys left out stay
    #[serde(
        default,
        deserialize_with = "given",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Map<String, Value>")]
    extra: Option<Map<String, Value>>,
}

#[tool_router(router = write_tools, vis = "pub(super)")]
impl Mcp {
    #[tool(
        description = "Add an item and answer it with its new ID",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn add_item(&self, Parameters(arguments): Parameters<Args<NewItem>>) -> Answer<Item> {
        let new = arguments.read()?;
        let draft = ItemDraft {
            name: new.name,
            description: new.description,
            quantity: new.quantity.unwrap_or(Quantity::ONE),
            location_id: new.location_id.map(LocationId),
            extra: new.extra,
            archived: new.archived,
            picture: None,
            tag_ids: Vec::new(),
        };
        Ok(Reply(self.service.create_item(&draft).await?))
    }

    #[tool(
        description = "Change an item: only the members given, so this also moves or archives it. \
                       Answers the item as it now is",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn edit_item(&self, Parameters(arguments): Parameters<Args<ItemChange>>) -> Answer<Item> {
        let change = arguments.read()?;
        let patch = ItemPatch {
            name: change.name,
            description: change.description,
            quantity: change.quantity,
            location_id: change.location_id.map(|id| id.map(LocationId)),
            extra: change.extra,
            archived: change.archived,
            picture: None,
            picture_attachment_ids: None,
            tag_ids: None,
        };
        let id = ItemId(change.id);
        Ok(Reply(self.service.patch_item(id, &patch).await?))
    }

    #[tool(
        description = "Add a location and answer it with its new ID",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn add_location(
        &self,
        Parameters(arguments): Parameters<Args<NewLocation>>,
    ) -> Answer<Location> {
        let new = arguments.read()?;
        let draft = LocationDraft {
            name: new.name,
            parent_id: new.parent_id.map(LocationId),
            description: new.description,
            extra: new.extra,
        };
        Ok(Reply(self.service.create_location(&draft).await?))
    }

    #[tool(
        description = "Change a location: only the members given, so this also moves it. Answers \
                       the location as it now is",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn edit_location(
        &self,
        Parameters(arguments): Parameters<Args<LocationChange>>,
    ) -> Answer<Location> {
        let change = arguments.read()?;
        let patch = LocationPatch {
            name: change.name,
            parent_id: change.parent_id.map(|id| id.map(LocationId)),
            description: change.description,
            extra: change.extra,
        };
        let id = LocationId(change.id);
        Ok(Reply(self.service.patch_location(id, &patch).await?))
    }

    #[tool(
        description = "Add a tag and answer it with its new ID. Use list_tags first: it may exist",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn add_tag(&self, Parameters(arguments): Parameters<Args<NewTag>>) -> Answer<Tag> {
        let new = arguments.read()?;
        Ok(Reply(self.service.create_tag(&new.name).await?))
    }

    #[tool(
        description = "Put tags on an item and take tags off it, all or none. Answers the tags it \
                       then has",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn edit_item_tags(
        &self,
        Parameters(arguments): Parameters<Args<TagChange>>,
    ) -> Answer<Vec<Tag>> {
        let change = arguments.read()?.checked()?;
        let item = ItemId(change.item_id);
        let add: Vec<TagId> = change.add.into_iter().map(TagId).collect();
        let remove: Vec<TagId> = change.remove.into_iter().map(TagId).collect();
        let tags = self.service.edit_item_tags(item, &add, &remove).await?;
        Ok(Reply(tags))
    }

    #[tool(
        description = "Add a timestamped comment to an item or a location and answer it with its \
                       new ID",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn add_comment(
        &self,
        Parameters(arguments): Parameters<Args<NewComment>>,
        extensions: Extensions,
    ) -> Answer<Comment> {
        let new = arguments.read()?;
        let target = CommentTarget::new(new.entity_type, new.entity_id);
        let parts = extensions.get::<Parts>();
        let credential = parts.and_then(|parts| credential(&parts.headers));
        let author = self.service.person_of(credential).await?;
        let comment = self.service.create_comment_by(author, target, &new.body);
        Ok(Reply(comment.await?))
    }

    #[tool(
        description = "Change the text of a comment and answer the comment as it now is",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn edit_comment(
        &self,
        Parameters(arguments): Parameters<Args<CommentChange>>,
    ) -> Answer<Comment> {
        let change = arguments.read()?;
        let id = CommentId(change.id);
        Ok(Reply(self.service.edit_comment(id, &change.body).await?))
    }
}
