use clap::{Args, Subcommand};
use prince_inventory_core::{
    Comment, CommentDraft, CommentId, CommentTarget, ItemId, LocationId, validate_comment,
};
use serde_json::json;

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::output::{escape_block, escape_line, timestamp_lines};
use crate::paging::{PageArgs, listing};

#[derive(Debug, Subcommand)]
pub enum CommentCommand {
    /// List the comments of an item or a location, oldest first
    List {
        #[command(flatten)]
        owner: Owner,
        #[command(flatten)]
        page: PageArgs,
    },
    /// Add a comment to an item or a location
    Add {
        #[command(flatten)]
        owner: Owner,
        /// The text of the comment
        #[arg(long, value_name = "TEXT")]
        body: String,
    },
    /// Edit a comment
    Edit {
        id: i64,
        /// The new text of the comment
        #[arg(long, value_name = "TEXT")]
        body: String,
    },
    /// Delete a comment
    Delete { id: i64 },
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
pub struct Owner {
    /// The item the comments belong to
    #[arg(long, value_name = "ID")]
    item: Option<i64>,

    /// The location the comments belong to
    #[arg(long, value_name = "ID")]
    location: Option<i64>,
}

impl Owner {
    fn target(&self) -> CommentTarget {
        match self.item {
            Some(item) => CommentTarget::Item(ItemId(item)),
            None => {
                let location = self.location.expect("the group requires one of the two");
                CommentTarget::Location(LocationId(location))
            }
        }
    }
}

pub async fn run(context: &Context, command: CommentCommand) -> Result<(), CliError> {
    match command {
        CommentCommand::List { owner, page } => {
            let comments = context
                .client
                .list_comments(owner.target(), page.request()?)
                .await?;
            context.answer(&comments, &listing(&comments, entry))
        }
        CommentCommand::Add { owner, body } => add(context, owner.target(), body).await,
        CommentCommand::Edit { id, body } => edit(context, CommentId(id), body).await,
        CommentCommand::Delete { id } => delete(context, CommentId(id)).await,
    }
}

async fn add(context: &Context, target: CommentTarget, body: String) -> Result<(), CliError> {
    let body = validate_comment(&body)?;
    let draft = CommentDraft { body };
    if context.dry_run {
        match target {
            CommentTarget::Item(item) => drop(context.client.get_item(item).await?),
            CommentTarget::Location(location) => drop(context.client.get_location(location).await?),
        }
        let collection = match target {
            CommentTarget::Item(_) => "items",
            CommentTarget::Location(_) => "locations",
        };
        let path = format_args!("{collection}/{}/comments", target.entity_id());
        return context.print_plan(&[PlannedWrite::new("POST", path).with_body(&draft)]);
    }
    let comment = context.client.create_comment(target, &draft).await?;
    context.answer(&comment, &details(&comment))
}

async fn edit(context: &Context, id: CommentId, body: String) -> Result<(), CliError> {
    let body = validate_comment(&body)?;
    let draft = CommentDraft { body };
    if context.dry_run {
        drop(context.client.get_comment(id).await?);
        let path = format_args!("comments/{}", id.0);
        return context.print_plan(&[PlannedWrite::new("PATCH", path).with_body(&draft)]);
    }
    let comment = context.client.edit_comment(id, &draft).await?;
    context.answer(&comment, &details(&comment))
}

async fn delete(context: &Context, id: CommentId) -> Result<(), CliError> {
    let comment = context.client.get_comment(id).await?;
    if context.dry_run {
        let path = format_args!("comments/{}", id.0);
        return context.print_plan(&[PlannedWrite::new("DELETE", path)]);
    }
    context.confirm(&format!(
        "Delete comment #{} on {} #{} ('{}')?",
        id.0,
        comment.target.entity_type().as_str(),
        comment.target.entity_id(),
        escape_line(&preview(&comment.body)),
    ))?;
    context.client.delete_comment(id).await?;
    context.answer(
        &json!({ "deleted": id }),
        &format!("deleted comment #{}", id.0),
    )
}

fn preview(body: &str) -> String {
    const MAX_CHARS: usize = 60;
    let first_line = body.lines().next().unwrap_or("");
    let mut chars = first_line.chars();
    let head: String = chars.by_ref().take(MAX_CHARS).collect();
    if chars.next().is_some() || body.contains('\n') {
        format!("{head}…")
    } else {
        head
    }
}

fn entry(comment: &Comment) -> String {
    let edited = if comment.updated_at != comment.created_at {
        format!(" (edited {})", escape_line(&comment.updated_at))
    } else {
        String::new()
    };
    let by = comment.author.as_ref().map_or_else(String::new, |author| {
        let removed = if author.removed { " (removed)" } else { "" };
        format!(" by {}{removed}", escape_line(&author.name))
    });
    format!(
        "#{} ({}{edited}){by}\n{}",
        comment.id.0,
        escape_line(&comment.created_at),
        escape_block(&comment.body),
    )
}

fn details(comment: &Comment) -> String {
    let target = comment.target;
    format!(
        "#{} ({}: #{})\n{}{}",
        comment.id.0,
        target.entity_type().as_str(),
        target.entity_id(),
        escape_block(&comment.body),
        timestamp_lines(&comment.created_at, &comment.updated_at),
    )
}
