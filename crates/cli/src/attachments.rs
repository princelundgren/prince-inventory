use clap::{Args, Subcommand};
use prince_inventory_core::{Attachment, AttachmentTarget, ItemId, LocationId};

use crate::context::Context;
use crate::error::CliError;
use crate::output::escape_line;
use crate::paging::{PageArgs, listing};

#[derive(Debug, Subcommand)]
pub enum AttachmentCommand {
    /// List the attachments of an item or a location, oldest first
    List {
        #[command(flatten)]
        owner: Owner,
        #[command(flatten)]
        page: PageArgs,
    },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct Owner {
    /// The item the files belong to
    #[arg(long, value_name = "ID")]
    item: Option<i64>,

    /// The location the files belong to
    #[arg(long, value_name = "ID")]
    location: Option<i64>,
}

impl Owner {
    fn target(&self) -> AttachmentTarget {
        match self.item {
            Some(item) => AttachmentTarget::Item(ItemId(item)),
            None => {
                let location = self.location.expect("the group requires one of the two");
                AttachmentTarget::Location(LocationId(location))
            }
        }
    }
}

pub async fn run(context: &Context, command: AttachmentCommand) -> Result<(), CliError> {
    match command {
        AttachmentCommand::List { owner, page } => {
            let attachments = context
                .client
                .list_attachments(owner.target(), page.request()?)
                .await?;
            context.answer(&attachments, &listing(&attachments, line))
        }
    }
}

/// The attachment on one line, for lists.
fn line(attachment: &Attachment) -> String {
    format!(
        "#{} {} ({}, {} bytes)",
        attachment.id.0,
        escape_line(attachment.filename.as_str()),
        escape_line(attachment.mime_type.as_str()),
        attachment.size_bytes
    )
}
