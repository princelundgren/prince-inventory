use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use prince_inventory_client::{ARCHIVE_TYPE, HOMEBOX_TYPE};
use prince_inventory_core::HomeboxImport;
use serde_json::json;
use tokio::fs::File;

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::output::escape_line;

#[derive(Debug, Subcommand)]
pub enum ImportCommand {
    /// Restore an archive that `export` saved, into an empty inventory
    Archive { file: PathBuf },
    /// Add the items and locations of a CSV file that Homebox exported
    Homebox(HomeboxArgs),
}

#[derive(Debug, Args)]
pub struct HomeboxArgs {
    file: PathBuf,

    /// Leave out the columns that have no item field yet, instead of making one for each that
    /// has values; importing again does not add them
    #[arg(long)]
    no_create_fields: bool,
}

pub async fn run(context: &Context, command: ImportCommand) -> Result<(), CliError> {
    match command {
        ImportCommand::Archive { file } => archive(context, &file).await,
        ImportCommand::Homebox(args) => homebox(context, &args).await,
    }
}

async fn archive(context: &Context, path: &Path) -> Result<(), CliError> {
    let (file, size_bytes) = open(path).await?;
    if context.dry_run {
        let request = PlannedWrite::new("PUT", "import/archive");
        return print_plan(context, request, ARCHIVE_TYPE, size_bytes);
    }
    context.client.restore_archive(file, size_bytes).await?;
    let restored = path.display().to_string();
    let text = format!("restored {}", escape_line(&restored));
    context.answer(&json!({ "restored": restored }), &text)
}

async fn homebox(context: &Context, args: &HomeboxArgs) -> Result<(), CliError> {
    let (file, size_bytes) = open(&args.file).await?;
    let create_fields = !args.no_create_fields;
    if context.dry_run {
        let path = format_args!("import/homebox?create_fields={create_fields}");
        let request = PlannedWrite::new("POST", path);
        return print_plan(context, request, HOMEBOX_TYPE, size_bytes);
    }
    let imported = context
        .client
        .import_homebox(file, size_bytes, create_fields)
        .await?;
    context.answer(&imported, &summary(&imported))
}

/// The file and its size.
async fn open(path: &Path) -> Result<(File, u64), CliError> {
    let cannot_read =
        |why: String| CliError::io(format!("cannot read '{}': {why}", path.display()));
    // Before it is opened, which waits for a writer when it is a named pipe.
    let found = tokio::fs::metadata(path)
        .await
        .map_err(|error| cannot_read(error.to_string()))?;
    let not_regular = || cannot_read("it is not a regular file".to_owned());
    if !found.is_file() {
        return Err(not_regular());
    }
    let file = File::open(path)
        .await
        .map_err(|error| cannot_read(error.to_string()))?;
    let opened = file
        .metadata()
        .await
        .map_err(|error| cannot_read(error.to_string()))?;
    if !opened.is_file() {
        return Err(not_regular());
    }
    Ok((file, opened.len()))
}

/// Shows the request with the type and size of the file in place of its content.
fn print_plan(
    context: &Context,
    request: PlannedWrite,
    media_type: &str,
    size_bytes: u64,
) -> Result<(), CliError> {
    let upload = json!({ "mime_type": media_type, "size_bytes": size_bytes });
    context.print_plan(&[request.with_body(&upload)])
}

fn summary(imported: &HomeboxImport) -> String {
    let mut text = format!(
        "items added: {}\nitems skipped: {}\nlocations added: {}\ntags added: {}",
        imported.items_added, imported.items_skipped, imported.locations_added, imported.tags_added
    );
    let fields = imported.fields_added.iter().map(|key| key.as_str());
    let columns = imported.columns_left_out.iter().map(String::as_str);
    for (label, names) in [
        ("fields added", fields.collect::<Vec<_>>()),
        ("columns left out", columns.collect()),
    ] {
        if !names.is_empty() {
            text.push_str(&format!("\n{label}: {}", escape_line(&names.join(", "))));
        }
    }
    text
}
