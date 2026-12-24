use clap::Subcommand;

use crate::context::Context;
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
}

pub async fn run(context: &Context, command: TagCommand) -> Result<(), CliError> {
    match command {
        TagCommand::List { page } => {
            let tags = context.client.list_tags(page.request()?).await?;
            context.answer(&tags, &listing(&tags, |tag| escape_line(&tag.name)))
        }
    }
}
