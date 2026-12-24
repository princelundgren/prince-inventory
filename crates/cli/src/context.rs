use std::fmt;

use prince_inventory_client::InventoryClient;
use serde::Serialize;
use serde_json::Value;

use crate::error::CliError;
use crate::output::{self, Format};

/// What a command that talks to the server works with.
pub struct Context {
    pub client: InventoryClient,
    pub format: Format,
    /// Whether to print the writes instead of sending them.
    pub dry_run: bool,
}

/// A write a dry run would have sent.
#[derive(Debug, Serialize)]
pub struct PlannedWrite {
    method: &'static str,
    /// The path with its query, from `/api/v1/` on.
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<Value>,
}

impl PlannedWrite {
    /// A write without a body to `path`, given from below `/api/v1/`.
    pub fn new(method: &'static str, path: impl fmt::Display) -> Self {
        Self {
            method,
            path: format!("/api/v1/{path}"),
            body: None,
        }
    }

    /// The write with `body` as its JSON body.
    ///
    /// # Panics
    ///
    /// If `body` cannot be written as JSON.
    pub fn with_body(self, body: &impl Serialize) -> Self {
        let body = serde_json::to_value(body).expect("API types serialize to JSON");
        Self {
            body: Some(body),
            ..self
        }
    }
}

impl fmt::Display for PlannedWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, self.path)?;
        if let Some(body) = &self.body {
            for line in output::json_text(body).lines() {
                write!(f, "\n  {line}")?;
            }
        }
        Ok(())
    }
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

    /// Prints what a dry run would have sent.
    pub fn print_plan(&self, requests: &[PlannedWrite]) -> Result<(), CliError> {
        #[derive(Serialize)]
        struct Plan<'a> {
            dry_run: bool,
            requests: &'a [PlannedWrite],
        }

        let mut text = "dry run, nothing is sent:".to_owned();
        for request in requests {
            text.push_str(&format!("\n{request}"));
        }
        let plan = Plan {
            dry_run: true,
            requests,
        };
        self.answer(&plan, &text)
    }
}
