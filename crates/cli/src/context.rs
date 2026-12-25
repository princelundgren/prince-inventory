use std::fmt;
use std::io::{BufRead, IsTerminal as _, Write};

use prince_inventory_client::InventoryClient;
use prince_inventory_core::json_text;
use serde::Serialize;
use serde_json::Value;

use crate::error::CliError;
use crate::output::{self, Format, escape_line};

/// What a command that talks to the server works with.
pub struct Context {
    pub client: InventoryClient,
    pub format: Format,
    /// Whether to print the writes instead of sending them.
    pub dry_run: bool,
    /// Whether to delete without asking.
    pub assume_yes: bool,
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
            for line in json_text(body).lines() {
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
            Format::Json => output::print(&json_text(value)),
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

    /// Passes when a deletion may go ahead: with `--yes`, or after the person at the terminal
    /// agreed to `question`. A run for a program, with `--json` or without a terminal, never asks.
    pub fn confirm(&self, question: &str) -> Result<(), CliError> {
        if self.assume_yes {
            return Ok(());
        }
        let stdin = std::io::stdin();
        if !may_ask(self.format, stdin.is_terminal()) {
            return Err(CliError::confirmation_required());
        }
        ask(question, stdin.lock(), std::io::stderr())
    }
}

fn may_ask(format: Format, stdin_is_terminal: bool) -> bool {
    format == Format::Text && stdin_is_terminal
}

fn ask(question: &str, mut answers: impl BufRead, mut prompt: impl Write) -> Result<(), CliError> {
    let mut answer = String::new();
    write!(prompt, "{} [y/N] ", escape_line(question))
        .and_then(|()| prompt.flush())
        .and_then(|()| answers.read_line(&mut answer))
        .map_err(|error| CliError::io(format!("cannot ask for confirmation: {error}")))?;
    match answer.trim().to_lowercase().as_str() {
        "y" | "yes" => Ok(()),
        _ => Err(CliError::cancelled()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_yes_agrees() {
        let code = |typed: &str| {
            ask("Delete?", typed.as_bytes(), Vec::new()).map_err(|error| (error.exit, error.code))
        };

        for typed in ["y\n", "yes\n", "Y\n"] {
            assert_eq!(code(typed), Ok(()), "{typed}");
        }
        for typed in ["", "\n", "n\n", "yess\n"] {
            assert_eq!(code(typed), Err((1, "cancelled".to_owned())), "{typed}");
        }
    }

    #[test]
    fn only_text_at_a_terminal_may_ask() {
        assert!(may_ask(Format::Text, true));
        assert!(!may_ask(Format::Text, false));
        assert!(!may_ask(Format::Json, true));
    }

    #[test]
    fn the_question_is_escaped() {
        let mut prompt = Vec::new();

        let _ = ask("Delete a\u{1b}b?", "n\n".as_bytes(), &mut prompt);

        assert_eq!(prompt, br"Delete a\u{1b}b? [y/N] ");
    }
}
