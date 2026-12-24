use clap::Args;
use prince_inventory_core::{Page, PageRequest};

use crate::error::CliError;

/// Which page of a list to print.
#[derive(Debug, Args)]
pub struct PageArgs {
    /// How many records to print, from 1 to 200 [default: 50]
    #[arg(long)]
    limit: Option<i64>,

    /// How many records to skip
    #[arg(long)]
    offset: Option<i64>,
}

impl PageArgs {
    /// The page the options ask for, refused if the API would not give it.
    pub fn request(&self) -> Result<PageRequest, CliError> {
        Ok(PageRequest::new(self.limit, self.offset)?)
    }
}

/// The page as text: a line for each record, and one that says when the list goes on.
pub fn listing<T>(page: &Page<T>, line: impl Fn(&T) -> String) -> String {
    let mut lines: Vec<String> = page.items.iter().map(line).collect();
    lines.extend(more_line(page));
    lines.join("\n")
}

fn more_line<T>(page: &Page<T>) -> Option<String> {
    let next = page
        .offset
        .saturating_add(i64::try_from(page.items.len()).unwrap_or(i64::MAX));
    (next < page.total).then(|| {
        format!(
            "{} more of {}: continue with --offset {next}",
            page.total - next,
            page.total
        )
    })
}
