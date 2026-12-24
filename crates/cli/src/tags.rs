use clap::Subcommand;
use prince_inventory_client::InventoryClient;
use prince_inventory_core::{MAX_PAGE_LIMIT, PageRequest, Tag, TagDraft, validate_name};
use serde_json::json;

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::output::escape_line;
use crate::paging::{PageArgs, listing};

#[derive(Debug, Subcommand)]
pub enum TagCommand {
    /// List the tags by name
    List {
        #[command(flatten)]
        page: PageArgs,
    },
    /// Add a tag
    Add { name: String },
    /// Delete a tag, taking it off every item
    Delete { name: String },
}

pub async fn run(context: &Context, command: TagCommand) -> Result<(), CliError> {
    match command {
        TagCommand::List { page } => {
            let tags = context.client.list_tags(page.request()?).await?;
            context.answer(&tags, &listing(&tags, |tag| escape_line(&tag.name)))
        }
        TagCommand::Add { name } => add(context, name).await,
        TagCommand::Delete { name } => delete(context, name).await,
    }
}

async fn add(context: &Context, name: String) -> Result<(), CliError> {
    validate_name(&name)?;
    let draft = TagDraft { name };
    if context.dry_run {
        return context.print_plan(&[PlannedWrite::new("POST", "tags").with_body(&draft)]);
    }
    let tag = context.client.create_tag(&draft).await?;
    context.answer(&tag, &format!("added tag {}", escape_line(&tag.name)))
}

async fn delete(context: &Context, name: String) -> Result<(), CliError> {
    let tag = find_tags(&context.client, &[name]).await?.swap_remove(0);
    if context.dry_run {
        let path = format!("tags/{}", tag.id.0);
        return context.print_plan(&[PlannedWrite::new("DELETE", path)]);
    }
    context.confirm(&format!(
        "Delete the tag '{}' and take it off every item?",
        tag.name
    ))?;
    context.client.delete_tag(tag.id).await?;
    let text = format!("deleted tag {}", escape_line(&tag.name));
    context.answer(&json!({ "deleted": tag.name }), &text)
}

/// The tags with these names, in the order given, ignoring case and surrounding space as the
/// server does.
///
/// Fails with `unknown_tag` for the first name that no tag has.
pub async fn find_tags(client: &InventoryClient, names: &[String]) -> Result<Vec<Tag>, CliError> {
    let folded = |name: &str| name.trim().to_lowercase();
    let wanted: Vec<String> = names.iter().map(|name| folded(name)).collect();
    let mut found: Vec<Option<Tag>> = vec![None; names.len()];
    let mut offset = 0;
    while found.iter().any(Option::is_none) {
        let request = PageRequest::new(Some(MAX_PAGE_LIMIT), Some(offset))?;
        let page = client.list_tags(request).await?;
        if page.items.is_empty() {
            break;
        }
        for tag in page.items {
            let name = folded(&tag.name);
            for (slot, _) in found.iter_mut().zip(&wanted).filter(|(_, w)| **w == name) {
                *slot = Some(tag.clone());
            }
            offset += 1;
        }
        if offset >= page.total {
            break;
        }
    }
    names
        .iter()
        .zip(found)
        .map(|(name, tag)| tag.ok_or_else(|| CliError::unknown_tag(name)))
        .collect()
}
