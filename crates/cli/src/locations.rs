use clap::{Args, Subcommand};
use prince_inventory_core::{
    EntityType, Location, LocationDraft, LocationId, LocationNode, check_extra_size,
    validate_description, validate_name,
};

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::extra;
use crate::output::{description_lines, escape_line, timestamp_lines};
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
            context.answer(&location, &details(&location))
        }
        LocationCommand::Add(args) => add(context, args).await,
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
    context.answer(&location, &details(&location))
}

/// The location on one line, for lists.
fn line(location: &Location) -> String {
    format!("#{} {}", location.id.0, escape_line(&location.name))
}

/// The location with everything stored about it, the description last.
fn details(location: &Location) -> String {
    let mut text = line(location);
    if let Some(parent) = location.parent_id {
        text.push_str(&format!("\nparent: #{}", parent.0));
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
