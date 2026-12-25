use std::io::{ErrorKind, Write as _};
use std::path::Path;

use prince_inventory_core::escape_hidden;

use crate::error::CliError;

/// How answers and errors are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
}

/// `text` on one line, every character [`escape_hidden`] replaces written as `\u{9b}`.
pub fn escape_line(text: &str) -> String {
    escape_hidden(text, |c| c.escape_unicode().to_string())
}

/// As [`escape_line`], but keeping the line breaks, `\r\n` included, with each line indented by
/// two spaces.
pub fn escape_block(text: &str) -> String {
    let lines: Vec<String> = text
        .replace("\r\n", "\n")
        .split('\n')
        .map(|line| format!("  {}", escape_line(line)))
        .collect();
    lines.join("\n")
}

/// When a record was created and last changed, each on a line that starts with a break.
pub fn timestamp_lines(created_at: &str, updated_at: &str) -> String {
    format!(
        "\ncreated: {}\nupdated: {}",
        escape_line(created_at),
        escape_line(updated_at)
    )
}

/// A record's description under a line that says so, starting with a break; nothing for an empty
/// one.
pub fn description_lines(description: &str) -> String {
    if description.is_empty() {
        return String::new();
    }
    format!("\ndescription:\n{}", escape_block(description))
}

/// Whether `--output` asks for standard output.
pub fn is_standard_output(output: &Path) -> bool {
    output == Path::new("-")
}

/// Writes `text` and a line break to standard output. A reader that has gone away, as `head`
/// does, is not an error.
pub fn print(text: &str) -> Result<(), CliError> {
    written(writeln!(std::io::stdout().lock(), "{text}"))
}

/// As [`print`], but writing `bytes` as they are.
pub fn write_bytes(bytes: &[u8]) -> Result<(), CliError> {
    let mut stdout = std::io::stdout().lock();
    written(stdout.write_all(bytes).and_then(|()| stdout.flush()))
}

fn written(result: std::io::Result<()>) -> Result<(), CliError> {
    match result {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => Err(CliError::io(format!(
            "cannot write to standard output: {error}"
        ))),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_shows_hidden_characters_by_their_code() {
        assert_eq!(escape_line("a\u{9b}\u{e0041}b"), r"a\u{9b}\u{e0041}b");
        let plain = "👩\u{200d}👧 é";
        assert_eq!(escape_line(plain), plain);
    }

    #[test]
    fn a_block_keeps_line_breaks_and_escapes_a_lone_return() {
        let block = escape_block("first\r\n\nover\rwritten\u{1b}\r");

        assert_eq!(block, "  first\n  \n  over\\u{d}written\\u{1b}\\u{d}");
        assert_eq!(escape_line("a\r\nb"), r"a\u{d}\u{a}b");
    }
}
