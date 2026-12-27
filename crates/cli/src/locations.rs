use std::collections::HashMap;

use clap::{Args, Subcommand};
use prince_inventory_core::{
    DeleteMode, EntityType, Location, LocationDraft, LocationId, LocationNode, LocationPatch,
    check_extra_size, validate_description, validate_name,
};
use serde_json::json;

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::extra;
use crate::output::{Format, description_lines, escape_line, timestamp_lines};
use crate::paging::{PageArgs, listing};

#[derive(Debug, Subcommand)]
pub enum LocationCommand {
    /// List the locations, oldest first
    List {
        #[command(flatten)]
        page: PageArgs,
    },
    /// Show all locations, each under the one it is in
    Tree,
    /// Show one location
    Get { id: i64 },
    /// Add a location
    Add(AddArgs),
    /// Change a location
    Edit(EditArgs),
    /// Move a location into another, or to the top level
    Move {
        id: i64,
        #[command(flatten)]
        destination: Destination,
    },
    /// Delete a location and its attachments, never an item
    Delete {
        id: i64,
        #[command(flatten)]
        contents: Contents,
    },
}

/// What becomes of what is in a deleted location; with neither, only an empty one is deleted.
#[derive(Debug, Args)]
#[group(multiple = false)]
pub struct Contents {
    /// Leave its items in no location and move its locations up a level
    #[arg(long)]
    unlink: bool,

    /// Move its items and locations to this location
    #[arg(long, value_name = "ID")]
    move_contents_to: Option<i64>,
}

impl Contents {
    fn delete_mode(&self) -> DeleteMode {
        match self.move_contents_to {
            Some(target) => DeleteMode::ReassignTo(LocationId(target)),
            None if self.unlink => DeleteMode::Unlink,
            None => DeleteMode::RefuseIfNotEmpty,
        }
    }
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct Destination {
    /// The location to move it into
    #[arg(long)]
    to: Option<i64>,

    /// Move it out of the location it is in
    #[arg(long)]
    top_level: bool,
}

#[derive(Debug, Args)]
pub struct AddArgs {
    #[arg(long)]
    name: String,

    /// The location this one is in
    #[arg(long)]
    parent_id: Option<i64>,

    #[arg(long)]
    description: Option<String>,

    /// A custom field's value; once for each choice of a field that takes several
    #[arg(long, value_name = "KEY=VALUE")]
    set: Vec<String>,
}

#[derive(Debug, Args)]
pub struct EditArgs {
    id: i64,

    #[arg(long)]
    name: Option<String>,

    #[arg(long)]
    description: Option<String>,

    /// A custom field's new value; once for each choice of a field that takes several
    #[arg(long, value_name = "KEY=VALUE")]
    set: Vec<String>,

    /// A custom field to remove the value of
    #[arg(long, value_name = "KEY")]
    unset: Vec<String>,
}

pub async fn run(context: &Context, command: LocationCommand) -> Result<(), CliError> {
    match command {
        LocationCommand::List { page } => {
            let locations = context.client.list_locations(page.request()?).await?;
            context.answer(&locations, &listing(&locations, line))
        }
        LocationCommand::Tree => {
            let tree = context.client.location_tree().await?;
            context.answer(&tree, &branches(&tree, 0).join("\n"))
        }
        LocationCommand::Get { id } => {
            let location = context.client.get_location(LocationId(id)).await?;
            answer(context, &location).await
        }
        LocationCommand::Add(args) => add(context, args).await,
        LocationCommand::Edit(args) => edit(context, args).await,
        // Without `--to`, the group leaves only `--top-level`.
        LocationCommand::Move { id, destination } => {
            move_to(context, LocationId(id), destination.to.map(LocationId)).await
        }
        LocationCommand::Delete { id, contents } => {
            delete(context, LocationId(id), contents.delete_mode()).await
        }
    }
}

async fn add(context: &Context, args: AddArgs) -> Result<(), CliError> {
    validate_name(&args.name)?;
    let mut draft = LocationDraft::new(args.name);
    if let Some(description) = args.description {
        validate_description(&description)?;
        draft.description = description;
    }
    draft.parent_id = args.parent_id.map(LocationId);
    draft.extra = extra::patch(&context.client, EntityType::Location, &args.set, &[]).await?;
    check_extra_size(&draft.extra)?;

    if context.dry_run {
        if let Some(parent) = draft.parent_id {
            context.client.get_location(parent).await?;
        }
        let write = PlannedWrite::new("POST", "locations").with_body(&draft);
        return context.print_plan(&[write]);
    }
    let location = context.client.create_location(&draft).await?;
    answer(context, &location).await
}

async fn edit(context: &Context, args: EditArgs) -> Result<(), CliError> {
    if let Some(name) = &args.name {
        validate_name(name)?;
    }
    if let Some(description) = &args.description {
        validate_description(description)?;
    }
    let entity = EntityType::Location;
    let extra = extra::patch(&context.client, entity, &args.set, &args.unset).await?;
    let patch = LocationPatch {
        name: args.name,
        parent_id: None,
        description: args.description,
        extra: (!extra.is_empty()).then_some(extra),
    };
    if patch.is_empty() {
        return Err(CliError::validation("nothing to change"));
    }

    let id = LocationId(args.id);
    if context.dry_run {
        let location = context.client.get_location(id).await?;
        if patch.extra.is_some() {
            check_extra_size(&patch.apply(&location).extra)?;
        }
        return context.print_plan(&[planned_patch(id, &patch)]);
    }
    let location = context.client.patch_location(id, &patch).await?;
    answer(context, &location).await
}

async fn move_to(
    context: &Context,
    id: LocationId,
    parent: Option<LocationId>,
) -> Result<(), CliError> {
    let patch = LocationPatch {
        parent_id: Some(parent),
        ..LocationPatch::default()
    };
    if context.dry_run {
        context.client.get_location(id).await?;
        if let Some(parent) = parent {
            context.client.get_location(parent).await?;
        }
        return context.print_plan(&[planned_patch(id, &patch)]);
    }
    let location = context.client.patch_location(id, &patch).await?;
    answer(context, &location).await
}

async fn delete(context: &Context, id: LocationId, mode: DeleteMode) -> Result<(), CliError> {
    let location = context.client.get_location(id).await?;
    if context.dry_run {
        if let DeleteMode::ReassignTo(target) = mode {
            context.client.get_location(target).await?;
        }
        return context.print_plan(&[planned_delete(id, mode)]);
    }
    let contents = match mode {
        DeleteMode::RefuseIfNotEmpty => String::new(),
        DeleteMode::Unlink => {
            ", leaving its items in no location and moving its locations up a level".to_owned()
        }
        DeleteMode::ReassignTo(target) => {
            format!(", moving its items and locations to #{}", target.0)
        }
    };
    context.confirm(&format!(
        "Delete location #{} '{}' and its attachments{contents}?",
        id.0, location.name
    ))?;
    context.client.delete_location(id, mode).await?;
    context.answer(
        &json!({ "deleted": id }),
        &format!("deleted location #{}", id.0),
    )
}

/// The request the client sends for this deletion.
fn planned_delete(id: LocationId, mode: DeleteMode) -> PlannedWrite {
    let query = match mode {
        DeleteMode::RefuseIfNotEmpty => "mode=refuse_if_not_empty".to_owned(),
        DeleteMode::Unlink => "mode=unlink".to_owned(),
        DeleteMode::ReassignTo(target) => format!("mode=reassign_to&target={}", target.0),
    };
    PlannedWrite::new("DELETE", format_args!("locations/{}?{query}", id.0))
}

fn planned_patch(id: LocationId, patch: &LocationPatch) -> PlannedWrite {
    PlannedWrite::new("PATCH", format_args!("locations/{}", id.0)).with_body(patch)
}

/// The location on one line, for lists.
fn line(location: &Location) -> String {
    format!("#{} {}", location.id.0, escape_line(&location.name))
}

async fn answer(context: &Context, location: &Location) -> Result<(), CliError> {
    let paths = LocationPaths::read(context, location.parent_id.is_some()).await;
    context.answer(location, &details(location, &paths))
}

/// The location with everything stored about it, the description last.
fn details(location: &Location, paths: &LocationPaths) -> String {
    let mut text = line(location);
    if let Some(parent) = location.parent_id {
        text.push_str(&format!("\nparent: {}", paths.named(parent)));
    }
    text.push_str(&timestamp_lines(&location.created_at, &location.updated_at));
    text.push_str(&extra::lines(&location.extra));
    text.push_str(&description_lines(&location.description));
    text
}

/// A line for each location, `depth` levels in, followed by those in it.
fn branches(nodes: &[LocationNode], depth: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for node in nodes {
        let indent = "  ".repeat(depth);
        lines.push(format!(
            "{indent}{} (#{})",
            escape_line(&node.name),
            node.id.0
        ));
        lines.extend(branches(&node.children, depth + 1));
    }
    lines
}

/// Where each location is, by name, for text output.
pub struct LocationPaths(HashMap<LocationId, String>);

impl LocationPaths {
    /// Reads the tree, if `context` prints text and a location is `needed`. A tree that cannot be
    /// read names no location rather than failing a command that has done its work.
    pub async fn read(context: &Context, needed: bool) -> Self {
        let mut paths = HashMap::new();
        if needed
            && context.format == Format::Text
            && let Ok(tree) = context.client.location_tree().await
        {
            add_paths(&mut paths, &tree, "");
        }
        Self(paths)
    }

    /// `Shed / Shelf (#2)`, or `#2` for a location whose names are not known.
    pub fn named(&self, id: LocationId) -> String {
        match self.0.get(&id) {
            Some(path) => format!("{path} (#{})", id.0),
            None => format!("#{}", id.0),
        }
    }
}

fn add_paths(paths: &mut HashMap<LocationId, String>, nodes: &[LocationNode], above: &str) {
    for node in nodes {
        let path = format!("{above}{}", escape_line(&node.name));
        add_paths(paths, &node.children, &format!("{path} / "));
        paths.insert(node.id, path);
    }
}
