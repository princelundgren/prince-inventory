use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use prince_inventory_core::{
    Attachment, AttachmentId, AttachmentTarget, Filename, ItemId, LocationId, MimeType,
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest as _, Sha256};
use url::form_urlencoded;

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::output::{self, escape_line};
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
    /// Save the file of an attachment, never over one that exists
    Get {
        id: i64,
        /// Where to save it, or - for standard output
        #[arg(long, value_name = "PATH|-")]
        output: PathBuf,
    },
    /// Delete an attachment and its file
    Delete { id: i64 },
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
        AttachmentCommand::Get { id, output } => get(context, AttachmentId(id), &output).await,
        AttachmentCommand::Delete { id } => delete(context, AttachmentId(id)).await,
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

/// Whether `--output` asks for standard output.
pub fn is_standard_output(output: &Path) -> bool {
    output == Path::new("-")
}

async fn get(context: &Context, id: AttachmentId, output: &Path) -> Result<(), CliError> {
    let to_standard_output = is_standard_output(output);
    // A dangling link counts as taken too.
    if !to_standard_output && output.symlink_metadata().is_ok() {
        return Err(cannot_save(output, "there is something there already"));
    }
    let attachment = context.client.get_attachment(id).await?;
    let content = context.client.download_attachment(&attachment).await?;
    if sha256(&content) != attachment.sha256.as_str() {
        return Err(CliError::unexpected_answer(format!(
            "the file of attachment #{} arrived damaged or incomplete: its SHA-256 differs from the record",
            id.0
        )));
    }
    if to_standard_output {
        return output::write_bytes(&content);
    }
    save(output, &content)?;
    let text = format!(
        "saved {} to {}",
        line(&attachment),
        escape_line(&output.display().to_string())
    );
    context.answer(&attachment, &text)
}

fn sha256(content: &[u8]) -> String {
    let digest = Sha256::digest(content);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Writes `content` to a new file at `path`, never to an existing one, and leaves no file behind
/// when that fails.
fn save(path: &Path, content: &[u8]) -> Result<(), CliError> {
    let mut file = File::create_new(path).map_err(|error| cannot_save(path, error))?;
    if let Err(error) = file.write_all(content) {
        drop(file);
        let left = match fs::remove_file(path) {
            Ok(()) => String::new(),
            Err(removal) => format!(", and the unfinished file stays: {removal}"),
        };
        return Err(cannot_save(path, format_args!("{error}{left}")));
    }
    Ok(())
}

fn cannot_save(path: &Path, why: impl fmt::Display) -> CliError {
    CliError::io(format!("cannot save to '{}': {why}", path.display()))
}

async fn delete(context: &Context, id: AttachmentId) -> Result<(), CliError> {
    let attachment = context.client.get_attachment(id).await?;
    if context.dry_run {
        let path = format_args!("attachments/{}", id.0);
        return context.print_plan(&[PlannedWrite::new("DELETE", path)]);
    }
    context.confirm(&format!(
        "Delete attachment #{} '{}'?",
        id.0,
        attachment.filename.as_str()
    ))?;
    context.client.delete_attachment(id).await?;
    context.answer(
        &json!({ "deleted": id }),
        &format!("deleted attachment #{}", id.0),
    )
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
