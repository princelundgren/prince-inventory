use clap::{Subcommand, ValueEnum};
use prince_inventory_core::{ArchivedFilter, Item, ItemId, Tag};
use serde::Serialize;
use serde_json::Value;

use crate::context::Context;
use crate::error::CliError;
use crate::output::{escape_block, escape_line};
use crate::paging::{PageArgs, listing};

#[derive(Debug, Subcommand)]
pub enum ItemCommand {
    /// List the items, oldest first
    List {
        /// Also list archived items, or only those
        #[arg(long)]
        archived: Option<Archived>,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Show one item with its tags
    Get { id: i64 },
    /// Search the items, best match first
    Search {
        query: String,
        /// Also search archived items, or only those
        #[arg(long)]
        archived: Option<Archived>,
        #[command(flatten)]
        page: PageArgs,
    },
}

/// What `--archived` takes; without it archived items are left out.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Archived {
    Include,
    Only,
}

fn filter(archived: Option<Archived>) -> ArchivedFilter {
    match archived {
        None => ArchivedFilter::Exclude,
        Some(Archived::Include) => ArchivedFilter::Include,
        Some(Archived::Only) => ArchivedFilter::Only,
    }
}

pub async fn run(context: &Context, command: ItemCommand) -> Result<(), CliError> {
    match command {
        ItemCommand::List { archived, page } => {
            let items = context
                .client
                .list_items(filter(archived), page.request()?)
                .await?;
            context.answer(&items, &listing(&items, line))
        }
        ItemCommand::Get { id } => get(context, ItemId(id)).await,
        ItemCommand::Search {
            query,
            archived,
            page,
        } => {
            let items = context
                .client
                .search_items(&query, filter(archived), page.request()?)
                .await?;
            context.answer(&items, &listing(&items, line))
        }
    }
}

/// An item with its tags, as the API gives the two.
#[derive(Serialize)]
struct Tagged {
    #[serde(flatten)]
    item: Item,
    tags: Vec<Tag>,
}

async fn get(context: &Context, id: ItemId) -> Result<(), CliError> {
    let item = context.client.get_item(id).await?;
    let tags = context.client.item_tags(id).await?;
    print_tagged(context, &Tagged { item, tags })
}

fn print_tagged(context: &Context, tagged: &Tagged) -> Result<(), CliError> {
    context.answer(tagged, &details(&tagged.item, &tagged.tags))
}

/// The item on one line, for lists.
fn line(item: &Item) -> String {
    let archived = if item.archived { ", archived" } else { "" };
    format!(
        "#{} {} (quantity {}{archived})",
        item.id.0,
        escape_line(&item.name),
        item.quantity.get()
    )
}

/// The item with everything stored about it and these tags, the description last.
fn details(item: &Item, tags: &[Tag]) -> String {
    let mut text = line(item);
    if let Some(location) = item.location_id {
        text.push_str(&format!("\nlocation: #{}", location.0));
    }
    text.push_str(&format!(
        "\ncreated: {}\nupdated: {}",
        escape_line(&item.created_at),
        escape_line(&item.updated_at)
    ));
    if !item.extra.is_empty() {
        text.push_str("\nfields:");
    }
    for (key, value) in &item.extra {
        let value = match value {
            Value::String(string) => string.clone(),
            other => other.to_string(),
        };
        text.push_str(&format!(
            "\n  {}: {}",
            escape_line(key),
            escape_line(&value)
        ));
    }
    if !tags.is_empty() {
        let names: Vec<String> = tags.iter().map(|tag| escape_line(&tag.name)).collect();
        text.push_str(&format!("\ntags: {}", names.join(", ")));
    }
    if !item.description.is_empty() {
        text.push_str(&format!(
            "\ndescription:\n{}",
            escape_block(&item.description)
        ));
    }
    text
}
