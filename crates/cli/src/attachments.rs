use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use prince_inventory_core::{Attachment, AttachmentTarget, Filename, ItemId, LocationId, MimeType};
use serde::Serialize;
use url::form_urlencoded;

use crate::context::{Context, PlannedWrite};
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
    /// Attach a file to an item or a location
    Add(AddArgs),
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

#[derive(Debug, Args)]
pub struct AddArgs {
    /// The file to attach
    path: PathBuf,

    #[command(flatten)]
    owner: Owner,

    /// Its media type [default: guessed from the extension of the stored name]
    #[arg(long = "type", value_name = "TYPE")]
    media_type: Option<String>,

    /// The name to store it under [default: the file's own]
    #[arg(long, value_name = "NAME")]
    filename: Option<String>,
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
        AttachmentCommand::Add(args) => add(context, args).await,
    }
}

async fn add(context: &Context, args: AddArgs) -> Result<(), CliError> {
    let target = args.owner.target();
    let filename = stored_name(&args.path, args.filename.as_deref())?;
    let media_type = match args.media_type {
        Some(given) => MimeType::parse(&given)?,
        None => guessed_type(&filename)?,
    };
    let content = fs::read(&args.path)
        .map_err(|error| CliError::io(format!("cannot read '{}': {error}", args.path.display())))?;

    if context.dry_run {
        match target {
            AttachmentTarget::Item(item) => drop(context.client.get_item(item).await?),
            AttachmentTarget::Location(location) => {
                drop(context.client.get_location(location).await?)
            }
        }
        let upload = Upload {
            filename: &filename,
            mime_type: &media_type,
            size_bytes: content.len(),
        };
        return context.print_plan(&[planned_upload(target, &upload)]);
    }
    let attachment = context
        .client
        .upload_attachment(target, &filename, &media_type, content)
        .await?;
    context.answer(&attachment, &details(&attachment))
}

/// The name given, or else the file's own.
fn stored_name(path: &Path, given: Option<&str>) -> Result<Filename, CliError> {
    let name = given.or_else(|| path.file_name().and_then(OsStr::to_str));
    let name = name.ok_or_else(|| {
        CliError::validation(format!(
            "'{}' has no name that can be stored, so give one with --filename",
            path.display()
        ))
    })?;
    Ok(Filename::parse(name)?)
}

fn guessed_type(filename: &Filename) -> Result<MimeType, CliError> {
    let guess = mime_guess::from_path(filename.as_str()).first_or_octet_stream();
    Ok(MimeType::parse(guess.essence_str())?)
}

/// What a dry run shows of an upload in place of the file.
#[derive(Serialize)]
struct Upload<'a> {
    filename: &'a Filename,
    mime_type: &'a MimeType,
    size_bytes: usize,
}

/// The request the client sends for this upload, its body replaced by `upload`.
fn planned_upload(target: AttachmentTarget, upload: &Upload<'_>) -> PlannedWrite {
    let collection = match target {
        AttachmentTarget::Item(_) => "items",
        AttachmentTarget::Location(_) => "locations",
    };
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("filename", upload.filename.as_str())
        .finish();
    let id = target.entity_id();
    PlannedWrite::new(
        "POST",
        format_args!("{collection}/{id}/attachments?{query}"),
    )
    .with_body(upload)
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

/// The attachment with everything stored about it.
fn details(attachment: &Attachment) -> String {
    let target = attachment.target;
    format!(
        "{}\n{}: #{}\nsha256: {}\ncreated: {}",
        line(attachment),
        target.entity_type().as_str(),
        target.entity_id(),
        escape_line(attachment.sha256.as_str()),
        escape_line(&attachment.created_at)
    )
}
