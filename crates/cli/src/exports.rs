use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use prince_inventory_client::{Export, ExportFormat};
use serde_json::json;
use tempfile::NamedTempFile;

use crate::context::Context;
use crate::error::CliError;
use crate::output::{escape_line, is_standard_output};

#[derive(Debug, Args)]
pub struct ExportArgs {
    /// What to write
    #[arg(long)]
    format: Format,

    /// Where to save it, or - for standard output
    #[arg(long, value_name = "PATH|-")]
    pub output: PathBuf,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    /// Everything with the attached files, as a .tar.gz to restore from
    Archive,
    /// The records alone, as the archive has them
    Json,
    /// One row for each item, for a spreadsheet and not to restore from
    Csv,
}

impl From<Format> for ExportFormat {
    fn from(format: Format) -> Self {
        match format {
            Format::Archive => Self::Archive,
            Format::Json => Self::Json,
            Format::Csv => Self::Csv,
        }
    }
}

pub async fn run(context: &Context, args: ExportArgs) -> Result<(), CliError> {
    let format = args.format.into();
    if is_standard_output(&args.output) {
        let mut export = context.client.export(format).await?;
        let cannot_write =
            |error: io::Error| CliError::io(format!("cannot write to standard output: {error}"));
        let mut stdout = io::stdout();
        receive(&mut export, &mut stdout, cannot_write).await?;
        return Ok(());
    }
    let size_bytes = save(context, format, &args.output).await?;
    let output = args.output.display().to_string();
    let text = format!("saved {} ({size_bytes} bytes)", escape_line(&output));
    context.answer(
        &json!({ "output": output, "size_bytes": size_bytes }),
        &text,
    )
}

/// Saves the export under `path`, which nothing may have yet, once it has arrived in full.
async fn save(context: &Context, format: ExportFormat, path: &Path) -> Result<u64, CliError> {
    let cannot_save = |why: &dyn fmt::Display| {
        CliError::io(format!("cannot save to '{}': {why}", path.display()))
    };
    // A dangling link counts as taken too.
    if path.symlink_metadata().is_ok() {
        return Err(cannot_save(&"there is something there already"));
    }
    let folder = match path.parent() {
        Some(parent) if parent != Path::new("") => parent,
        _ => Path::new("."),
    };
    let mut file = tempfile::Builder::new()
        .prefix(".pinv-export-")
        .tempfile_in(folder)
        .map_err(|error| cannot_save(&error))?;
    let mut export = context.client.export(format).await?;
    let size_bytes = receive(&mut export, &mut file, |error| cannot_save(&error)).await?;
    // On the disk before it has its name, so that a crash leaves no broken backup under it.
    file.as_file()
        .sync_all()
        .map_err(|error| cannot_save(&error))?;
    give_name(file, path).map_err(|error| cannot_save(&error))?;
    Ok(size_bytes)
}

/// Renames the file to `path`, never over a file that is there.
fn give_name(file: NamedTempFile, path: &Path) -> io::Result<()> {
    let Err(refused) = file.persist_noclobber(path) else {
        return Ok(());
    };
    // Some file systems, as exFAT on macOS, cannot rename without replacing. There, the name is
    // taken with an empty file first.
    File::create_new(path)?;
    if let Err(failed) = refused.file.persist(path) {
        let _ = fs::remove_file(path);
        return Err(failed.error);
    }
    Ok(())
}

/// Writes the export to `target` as it arrives, and returns its size.
async fn receive(
    export: &mut Export,
    target: &mut impl Write,
    cannot_write: impl Fn(io::Error) -> CliError,
) -> Result<u64, CliError> {
    let mut size_bytes = 0;
    while let Some(chunk) = export.chunk().await? {
        let chunk = chunk.as_ref();
        target.write_all(chunk).map_err(&cannot_write)?;
        size_bytes += chunk.len() as u64;
    }
    target.flush().map_err(cannot_write)?;
    if size_bytes == 0 {
        return Err(CliError::unexpected_answer("the export is empty"));
    }
    Ok(size_bytes)
}
