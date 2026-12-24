use prince_inventory_client::InventoryClient;
use serde::Serialize;

use crate::error::CliError;
use crate::output::{self, Format};

/// What a command that talks to the server works with.
pub struct Context {
    pub client: InventoryClient,
    pub format: Format,
}

impl Context {
    /// Prints `value` as JSON, or else `text`. Empty text prints nothing.
    pub fn answer<T: Serialize>(&self, value: &T, text: &str) -> Result<(), CliError> {
        match self.format {
            Format::Json => output::print(&output::json_text(value)),
            Format::Text if text.is_empty() => Ok(()),
            Format::Text => output::print(text),
        }
    }
}
