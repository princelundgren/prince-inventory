use clap::Subcommand;
use prince_inventory_core::{TagDraft, validate_name};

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
}

pub async fn run(context: &Context, command: TagCommand) -> Result<(), CliError> {
    match command {
        TagCommand::List { page } => {
            let tags = context.client.list_tags(page.request()?).await?;
            context.answer(&tags, &listing(&tags, |tag| escape_line(&tag.name)))
        }
        TagCommand::Add { name } => add(context, name).await,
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
