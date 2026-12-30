//! Generates a reproducible archive v3 `.tar.gz` containing the 300-item sample household dataset.
//!
//! Usage:
//!   cargo run -p prince-inventory-server --example sample_archive -- [output.tar.gz]

mod dataset;

use std::error::Error;
use std::fs;
use std::path::PathBuf;

use dataset::{build_sample_archive, default_demo_dir};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let output = match args.next().as_deref() {
        Some("-h" | "--help") => {
            println!(
                "Usage: cargo run -p prince-inventory-server --example sample_archive -- [OUTPUT_PATH]\n\
                 \n\
                 Writes a reproducible PrinceInventory archive v3 (.tar.gz) with the sample household\n\
                 dataset (default: sample-inventory.tar.gz). Import into an empty server with:\n\
                 \n\
                 \x20 pinv import archive <OUTPUT_PATH>"
            );
            return Ok(());
        }
        Some(option) if option.starts_with('-') => {
            return Err(format!("unknown option '{option}', see --help").into());
        }
        Some(path) => PathBuf::from(path),
        None => PathBuf::from("sample-inventory.tar.gz"),
    };
    if args.next().is_some() {
        return Err("expected at most one output path argument".into());
    }

    let (archive, stats) = build_sample_archive(&default_demo_dir()).await?;
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(&output, &archive)?;

    println!(
        "Wrote {} ({} bytes): {} items ({} active, {} archived), {} locations, {} tags, \
         {} fields, {} attachments ({} files), {} comments ({} edited).",
        output.display(),
        archive.len(),
        stats.items,
        stats.active_items,
        stats.archived_items,
        stats.locations,
        stats.tags,
        stats.fields,
        stats.attachments,
        stats.unique_files,
        stats.comments,
        stats.edited_comments,
    );
    Ok(())
}
