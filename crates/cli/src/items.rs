use clap::{Args, Subcommand, ValueEnum};
use prince_inventory_client::{ClientError, InventoryClient};
use prince_inventory_core::{
    ArchivedFilter, AttachmentTarget, EntityType, FieldFilter, Item, ItemDraft, ItemFilter, ItemId,
    ItemPatch, LocationFilter, LocationId, MAX_PAGE_LIMIT, Page, PageRequest, Quantity,
    QuantityAdjustment, Tag, TagId, TagMode, ValidationError, check_extra_size,
    validate_description, validate_name,
};
use serde::Serialize;
use serde_json::json;

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::extra;
use crate::locations::LocationPaths;
use crate::output::{Format, description_lines, escape_line, timestamp_lines};
use crate::paging::{PageArgs, listing};
use crate::pictures::find_picture;
use crate::tags::find_tags;

#[derive(Debug, Subcommand)]
pub enum ItemCommand {
    /// List the items, newest first
    List {
        #[command(flatten)]
        filter: FilterArgs,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Show one item with its tags, and in text output the names of its files
    Get { id: i64 },
    /// Search the items, best match first; each word matches from the start of a word
    Search {
        query: String,
        #[command(flatten)]
        filter: FilterArgs,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Add an item
    Add(AddArgs),
    /// Change an item and its tags
    Edit(EditArgs),
    /// Move an item to a location, or out of one
    Move {
        id: i64,
        #[command(flatten)]
        destination: Destination,
    },
    /// Add to the quantity, or with a negative number take from it
    Adjust {
        id: i64,
        #[arg(allow_negative_numbers = true)]
        delta: i64,
    },
    /// Delete an item and its attachments
    Delete { id: i64 },
}

/// Which items to look at; an item must meet all of these.
#[derive(Debug, Args)]
pub struct FilterArgs {
    /// Also take archived items, or only those
    #[arg(long)]
    archived: Option<Archived>,

    /// Only items in this location
    #[arg(long, value_name = "ID")]
    location: Option<i64>,

    /// With --location, also items in the locations inside it
    #[arg(long, requires = "location")]
    nested: bool,

    /// Only items with this tag; more than once, with every one of them
    #[arg(long, value_name = "NAME")]
    tag: Vec<String>,

    /// Only items whose custom field has exactly this value, or has it among its choices;
    /// repeated values for the same key combine with OR, different keys with AND
    #[arg(long, value_name = "KEY=VALUE")]
    field: Vec<String>,

    /// Only items whose number or date field is at least this; an item must meet every bound
    #[arg(long, value_name = "KEY=BOUND")]
    field_min: Vec<String>,

    /// Only items whose number or date field is at most this; an item must meet every bound
    #[arg(long, value_name = "KEY=BOUND")]
    field_max: Vec<String>,

    /// Only items with this in their name, ignoring case
    #[arg(long, value_name = "TEXT")]
    name: Option<String>,

    /// Only items with at least this quantity
    #[arg(long, value_name = "NUMBER")]
    quantity_min: Option<i64>,

    /// Only items with at most this quantity
    #[arg(long, value_name = "NUMBER")]
    quantity_max: Option<i64>,

    /// Only items added at or after this time, as 2027-01-31T00:00:00Z
    #[arg(long, value_name = "TIME")]
    created_from: Option<String>,

    /// Only items added before this time
    #[arg(long, value_name = "TIME")]
    created_before: Option<String>,

    /// Only items changed at or after this time
    #[arg(long, value_name = "TIME")]
    updated_from: Option<String>,

    /// Only items changed before this time
    #[arg(long, value_name = "TIME")]
    updated_before: Option<String>,
}

fn parse_fields(raw: &[String]) -> Result<Vec<FieldFilter>, ValidationError> {
    raw.iter().map(|raw| FieldFilter::parse(raw)).collect()
}

impl FilterArgs {
    /// The filter for the API, with each tag's ID looked up by its name.
    async fn look_up(self, client: &InventoryClient) -> Result<ItemFilter, CliError> {
        let fields = parse_fields(&self.field)?;
        let field_min = parse_fields(&self.field_min)?;
        let field_max = parse_fields(&self.field_max)?;
        let quantity_min = self.quantity_min.map(Quantity::new).transpose()?;
        let quantity_max = self.quantity_max.map(Quantity::new).transpose()?;
        let tags = find_tags(client, &self.tag).await?;
        Ok(ItemFilter {
            archived: match self.archived {
                None => ArchivedFilter::Exclude,
                Some(Archived::Include) => ArchivedFilter::Include,
                Some(Archived::Only) => ArchivedFilter::Only,
            },
            location: self.location.map(|id| LocationFilter {
                id: LocationId(id),
                nested: self.nested,
            }),
            tags: tags.into_iter().map(|tag| tag.id).collect(),
            tag_mode: TagMode::All,
            fields,
            field_min,
            field_max,
            name: self.name,
            quantity_min,
            quantity_max,
            created_from: self.created_from,
            created_before: self.created_before,
            updated_from: self.updated_from,
            updated_before: self.updated_before,
        })
    }
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct Destination {
    /// The location to move the item to
    #[arg(long)]
    to: Option<i64>,

    /// Take the item out of its location
    #[arg(long)]
    nowhere: bool,
}

#[derive(Debug, Args)]
pub struct AddArgs {
    #[arg(long)]
    name: String,

    #[arg(long)]
    description: Option<String>,

    /// How many there are [default: 1]
    #[arg(long)]
    quantity: Option<i64>,

    /// The location the item is in
    #[arg(long)]
    location_id: Option<i64>,

    /// A custom field's value; once for each choice of a field that takes several
    #[arg(long, value_name = "KEY=VALUE")]
    set: Vec<String>,

    /// The name of an existing tag to put on the item
    #[arg(long, value_name = "NAME")]
    tag: Vec<String>,

    /// The drawing shown for the item while it has no photo; find one with `pinv pictures`
    #[arg(long, value_name = "ID")]
    picture: Option<String>,
}

#[derive(Debug, Args)]
pub struct EditArgs {
    id: i64,

    #[arg(long)]
    name: Option<String>,

    #[arg(long)]
    description: Option<String>,

    #[arg(long)]
    quantity: Option<i64>,

    /// A custom field's new value; once for each choice of a field that takes several
    #[arg(long, value_name = "KEY=VALUE")]
    set: Vec<String>,

    /// A custom field to remove the value of
    #[arg(long, value_name = "KEY")]
    unset: Vec<String>,

    /// The name of an existing tag to put on the item
    #[arg(long, value_name = "NAME")]
    add_tag: Vec<String>,

    /// The name of a tag to take off the item
    #[arg(long, value_name = "NAME")]
    remove_tag: Vec<String>,

    /// The drawing shown for the item while it has no photo; find one with `pinv pictures`
    #[arg(long, value_name = "ID", conflicts_with = "no_picture")]
    picture: Option<String>,

    /// Take the drawing off the item
    #[arg(long)]
    no_picture: bool,

    /// Leave the item out of lists and searches
    #[arg(long, conflicts_with = "unarchive")]
    archive: bool,

    /// Bring an archived item back
    #[arg(long)]
    unarchive: bool,
}

/// What `--archived` takes; without it archived items are left out.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Archived {
    Include,
    Only,
}

pub async fn run(context: &Context, command: ItemCommand) -> Result<(), CliError> {
    match command {
        ItemCommand::List { filter, page } => {
            let page = page.request()?;
            let filter = filter.look_up(&context.client).await?;
            let items = context.client.list_items(&filter, page).await?;
            answer_list(context, &items).await
        }
        ItemCommand::Get { id } => get(context, ItemId(id)).await,
        ItemCommand::Search {
            query,
            filter,
            page,
        } => {
            let page = page.request()?;
            let filter = filter.look_up(&context.client).await?;
            let items = context.client.search_items(&query, &filter, page).await?;
            answer_list(context, &items).await
        }
        ItemCommand::Add(args) => add(context, args).await,
        ItemCommand::Edit(args) => edit(context, args).await,
        // Without `--to`, the group leaves only `--nowhere`.
        ItemCommand::Move { id, destination } => {
            move_to(context, ItemId(id), destination.to.map(LocationId)).await
        }
        ItemCommand::Adjust { id, delta } => adjust(context, ItemId(id), delta).await,
        ItemCommand::Delete { id } => delete(context, ItemId(id)).await,
    }
}

async fn add(context: &Context, args: AddArgs) -> Result<(), CliError> {
    validate_name(&args.name)?;
    let mut draft = ItemDraft::new(args.name);
    if let Some(description) = args.description {
        validate_description(&description)?;
        draft.description = description;
    }
    if let Some(quantity) = args.quantity {
        draft.quantity = Quantity::new(quantity)?;
    }
    draft.location_id = args.location_id.map(LocationId);
    if let Some(picture) = &args.picture {
        draft.picture = Some(find_picture(&context.client, picture).await?);
    }
    for tag in find_tags(&context.client, &args.tag).await? {
        if !draft.tag_ids.contains(&tag.id) {
            draft.tag_ids.push(tag.id);
        }
    }
    draft.extra = extra::patch(&context.client, EntityType::Item, &args.set, &[]).await?;
    check_extra_size(&draft.extra)?;

    let write = PlannedWrite::new("POST", "items").with_body(&draft);
    if context.dry_run {
        if let Some(location) = draft.location_id {
            context.client.get_location(location).await?;
        }
        return context.print_plan(&[write]);
    }
    let item = context.client.create_item(&draft).await?;
    finish(context, item.id, Some(item), vec![write], &[]).await
}

async fn edit(context: &Context, args: EditArgs) -> Result<(), CliError> {
    if let Some(name) = &args.name {
        validate_name(name)?;
    }
    if let Some(description) = &args.description {
        validate_description(description)?;
    }
    let quantity = args.quantity.map(Quantity::new).transpose()?;
    let added = find_tags(&context.client, &args.add_tag).await?;
    let removed = find_tags(&context.client, &args.remove_tag).await?;
    if let Some(tag) = added.iter().find(|tag| removed.contains(tag)) {
        return Err(CliError::validation(format!(
            "the tag '{}' is given to both --add-tag and --remove-tag",
            tag.name
        )));
    }
    let changes: Vec<TagChange> = added
        .into_iter()
        .map(|tag| TagChange::Add(tag.id))
        .chain(removed.into_iter().map(|tag| TagChange::Remove(tag.id)))
        .collect();
    let extra = extra::patch(&context.client, EntityType::Item, &args.set, &args.unset).await?;
    let picture = match &args.picture {
        Some(picture) => Some(Some(find_picture(&context.client, picture).await?)),
        None => args.no_picture.then_some(None),
    };
    let patch = ItemPatch {
        name: args.name,
        description: args.description,
        quantity,
        location_id: None,
        extra: (!extra.is_empty()).then_some(extra),
        archived: (args.archive || args.unarchive).then_some(args.archive),
        picture,
        picture_attachment_ids: None,
        tag_ids: None,
    };
    if patch.is_empty() && changes.is_empty() {
        return Err(CliError::validation("nothing to change"));
    }

    let id = ItemId(args.id);
    let write = (!patch.is_empty()).then(|| planned_patch(id, &patch));
    if context.dry_run {
        let item = context.client.get_item(id).await?;
        if patch.extra.is_some() {
            check_extra_size(&patch.apply(&item)?.extra)?;
        }
        let mut plan: Vec<PlannedWrite> = write.into_iter().collect();
        plan.extend(changes.iter().map(|change| change.planned(id)));
        return context.print_plan(&plan);
    }
    let patched = match write {
        Some(_) => Some(context.client.patch_item(id, &patch).await?),
        None => None,
    };
    finish(context, id, patched, write.into_iter().collect(), &changes).await
}

async fn move_to(
    context: &Context,
    id: ItemId,
    location: Option<LocationId>,
) -> Result<(), CliError> {
    let patch = ItemPatch {
        location_id: Some(location),
        ..ItemPatch::default()
    };
    let write = planned_patch(id, &patch);
    if context.dry_run {
        context.client.get_item(id).await?;
        if let Some(location) = location {
            context.client.get_location(location).await?;
        }
        return context.print_plan(&[write]);
    }
    let item = context.client.patch_item(id, &patch).await?;
    let shown = answer_placed(context, &item).await;
    shown.map_err(|error| error.after(id.0, vec![write]))
}

async fn adjust(context: &Context, id: ItemId, delta: i64) -> Result<(), CliError> {
    let write = PlannedWrite::new("POST", format_args!("items/{}/adjust", id.0))
        .with_body(&QuantityAdjustment { delta });
    if context.dry_run {
        let item = context.client.get_item(id).await?;
        let quantity = item.quantity.get().checked_add(delta);
        Quantity::new(quantity.ok_or_else(|| CliError::validation("the result is too large"))?)?;
        return context.print_plan(&[write]);
    }
    let item = context.client.adjust_quantity(id, delta).await?;
    let shown = answer_placed(context, &item).await;
    shown.map_err(|error| error.after(id.0, vec![write]))
}

async fn delete(context: &Context, id: ItemId) -> Result<(), CliError> {
    let item = context.client.get_item(id).await?;
    let write = PlannedWrite::new("DELETE", format_args!("items/{}", id.0));
    if context.dry_run {
        return context.print_plan(&[write]);
    }
    context.confirm(&format!(
        "Delete item #{} '{}' and its attachments?",
        id.0, item.name
    ))?;
    context.client.delete_item(id).await?;
    let shown = context.answer(
        &json!({ "deleted": id }),
        &format!("deleted item #{}", id.0),
    );
    shown.map_err(|error| error.after(id.0, vec![write]))
}

fn planned_patch(id: ItemId, patch: &ItemPatch) -> PlannedWrite {
    PlannedWrite::new("PATCH", format_args!("items/{}", id.0)).with_body(patch)
}

#[derive(Debug, Clone, Copy)]
enum TagChange {
    Add(TagId),
    Remove(TagId),
}

impl TagChange {
    /// The write that makes the change to `item`.
    fn planned(self, item: ItemId) -> PlannedWrite {
        let (method, tag) = match self {
            Self::Add(tag) => ("PUT", tag),
            Self::Remove(tag) => ("DELETE", tag),
        };
        PlannedWrite::new(method, format_args!("items/{}/tags/{}", item.0, tag.0))
    }

    async fn send(self, client: &InventoryClient, item: ItemId) -> Result<(), ClientError> {
        match self {
            Self::Add(tag) => client.add_item_tag(item, tag).await,
            Self::Remove(tag) => client.remove_item_tag(item, tag).await,
        }
    }
}

/// Makes the tag changes to the item, then prints it with its tags. `written` is the item as the
/// write before this answered, if there was one. A failure says what was `done` before it.
async fn finish(
    context: &Context,
    id: ItemId,
    written: Option<Item>,
    mut done: Vec<PlannedWrite>,
    changes: &[TagChange],
) -> Result<(), CliError> {
    for &change in changes {
        if let Err(error) = change.send(&context.client, id).await {
            return Err(CliError::from(error).after(id.0, done));
        }
        done.push(change.planned(id));
    }
    let shown = match tagged(&context.client, id, written).await {
        Ok(tagged) => print_tagged(context, &tagged, &[]).await,
        Err(error) => Err(error.into()),
    };
    shown.map_err(|error| error.after(id.0, done))
}

/// An item with its tags, as the API gives the two.
#[derive(Serialize)]
struct Tagged {
    #[serde(flatten)]
    item: Item,
    tags: Vec<Tag>,
}

async fn get(context: &Context, id: ItemId) -> Result<(), CliError> {
    let tagged = tagged(&context.client, id, None).await?;
    let files = match context.format {
        Format::Text => file_names(&context.client, id).await?,
        Format::Json => Vec::new(),
    };
    print_tagged(context, &tagged, &files).await
}

/// The names of the item's files, escaped, and after a page of them how many more there are.
async fn file_names(client: &InventoryClient, id: ItemId) -> Result<Vec<String>, CliError> {
    let target = AttachmentTarget::Item(id);
    let page = PageRequest::new(Some(MAX_PAGE_LIMIT), None)?;
    let files = client.list_attachments(target, page).await?;
    let mut names: Vec<String> = files
        .items
        .iter()
        .map(|file| escape_line(file.filename.as_str()))
        .collect();
    let more = files.total - i64::try_from(names.len()).unwrap_or(i64::MAX);
    if more > 0 {
        names.push(format!("and {more} more"));
    }
    Ok(names)
}

/// The item with its tags, reading the item unless it is already `known`.
async fn tagged(
    client: &InventoryClient,
    id: ItemId,
    known: Option<Item>,
) -> Result<Tagged, ClientError> {
    let item = match known {
        Some(item) => item,
        None => client.get_item(id).await?,
    };
    let tags = client.item_tags(id).await?;
    Ok(Tagged { item, tags })
}

async fn print_tagged(
    context: &Context,
    tagged: &Tagged,
    files: &[String],
) -> Result<(), CliError> {
    let paths = LocationPaths::read(context, tagged.item.location_id.is_some()).await;
    context.answer(tagged, &details(&tagged.item, &tagged.tags, files, &paths))
}

async fn answer_list(context: &Context, items: &Page<Item>) -> Result<(), CliError> {
    let placed = items.items.iter().any(|item| item.location_id.is_some());
    let paths = LocationPaths::read(context, placed).await;
    let text = listing(items, |item| match item.location_id {
        Some(location) => format!("{} in {}", line(item), paths.named(location)),
        None => line(item),
    });
    context.answer(items, &text)
}

async fn answer_placed(context: &Context, item: &Item) -> Result<(), CliError> {
    let paths = LocationPaths::read(context, item.location_id.is_some()).await;
    context.answer(item, &placed(item, &paths))
}

/// The item on one line, without its location.
fn line(item: &Item) -> String {
    let archived = if item.archived { ", archived" } else { "" };
    format!(
        "#{} {} (quantity {}{archived})",
        item.id.0,
        escape_line(&item.name),
        item.quantity.get()
    )
}

/// The item on one line, and its location on a second if it has one.
fn placed(item: &Item, paths: &LocationPaths) -> String {
    let mut text = line(item);
    if let Some(location) = item.location_id {
        text.push_str(&format!("\nlocation: {}", paths.named(location)));
    }
    text
}

/// The item with everything stored about it, these tags and these file names, the description
/// last.
fn details(item: &Item, tags: &[Tag], files: &[String], paths: &LocationPaths) -> String {
    let mut text = placed(item, paths);
    text.push_str(&timestamp_lines(&item.created_at, &item.updated_at));
    if let Some(picture) = &item.picture {
        text.push_str(&format!("\npicture: {}", escape_line(picture.as_str())));
    }
    if !item.image_ids.is_empty() {
        let ids: Vec<String> = item.image_ids.iter().map(|id| id.0.to_string()).collect();
        text.push_str(&format!("\nimages: {}", ids.join(", ")));
    }
    text.push_str(&extra::lines(&item.extra));
    if !tags.is_empty() {
        let names: Vec<String> = tags.iter().map(|tag| escape_line(&tag.name)).collect();
        text.push_str(&format!("\ntags: {}", names.join(", ")));
    }
    if !files.is_empty() {
        text.push_str(&format!("\nfiles: {}", files.join(", ")));
    }
    text.push_str(&description_lines(&item.description));
    text
}
