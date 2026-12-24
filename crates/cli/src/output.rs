use std::fmt::Write as _;
use std::io::{ErrorKind, Write as _};

use serde::Serialize;

use crate::error::CliError;

/// How answers and errors are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
}

/// Whether a character can steer a terminal or disguise what it shows: a control character or
/// one of Unicode's bidirectional controls.
fn steers(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// `text` on one line, every steering character written as `\u{9b}`.
pub fn escape_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for c in text.chars() {
        if steers(c) {
            line.extend(c.escape_unicode());
        } else {
            line.push(c);
        }
    }
    line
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

/// `value` as pretty-printed JSON, every steering character written as `\uXXXX`.
///
/// # Panics
///
/// If `value` cannot be written as JSON, as a map whose keys are not strings cannot.
pub fn json_text<T: Serialize>(value: &T) -> String {
    let pretty = serde_json::to_string_pretty(value).expect("API types serialize to JSON");
    let mut json = String::with_capacity(pretty.len());
    for c in pretty.chars() {
        // A raw line break is the printer's own: in a string it is already escaped.
        if c != '\n' && steers(c) {
            write!(json, "\\u{:04x}", u32::from(c)).expect("writing to a string");
        } else {
            json.push(c);
        }
    }
    json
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

    /// The first and last of each range that steers a terminal or disguises text.
    const STEERING: [char; 14] = [
        '\0', '\u{1f}', '\u{7f}', '\u{80}', '\u{9f}', '\u{61c}', '\u{200e}', '\u{200f}',
        '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}', '\n', '\r',
    ];

    #[test]
    fn text_and_json_escape_every_steering_character() {
        for c in STEERING {
            let stored = format!("a{c}b");

            let line = escape_line(&stored);
            let json = json_text(&stored);

            assert_eq!(line, format!("a\\u{{{:x}}}b", u32::from(c)));
            assert!(!json.contains(c), "{c:?} in {json}");
        }
        assert_eq!(escape_line("a\u{9b}b"), r"a\u{9b}b");
        assert_eq!(json_text(&"a\u{202e}b"), r#""a\u202eb""#);
        // The neighbours of the ranges are ordinary text.
        let plain = " ~\u{a0}\u{61b}\u{200d}\u{2029}\u{202f}\u{2065}\u{206a}é";
        assert_eq!(escape_line(plain), plain);
        assert_eq!(json_text(&plain), format!("\"{plain}\""));
    }

    #[test]
    fn json_text_reads_back_to_the_same_value() {
        let stored: String = STEERING.iter().chain(&['"', '\\', 'å']).collect();
        let value = serde_json::json!({ "name": stored, "list": [1, null] });

        let written = json_text(&value);

        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&written).unwrap(),
            value
        );
        assert!(written.contains("\n  "), "pretty-printed: {written}");
    }

    #[test]
    fn a_block_keeps_line_breaks_and_escapes_a_lone_return() {
        let block = escape_block("first\r\n\nover\rwritten\u{1b}\r");

        assert_eq!(block, "  first\n  \n  over\\u{d}written\\u{1b}\\u{d}");
        assert_eq!(escape_line("a\r\nb"), r"a\u{d}\u{a}b");
    }
}
