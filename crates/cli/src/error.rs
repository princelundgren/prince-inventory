use std::error::Error;
use std::io::Write as _;

use prince_inventory_client::ClientError;
use prince_inventory_core::{ValidationError, json_text};
use serde::Serialize;

use crate::context::PlannedWrite;
use crate::output::{Format, escape_line};

const EXIT_ERROR: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_NOT_FOUND: u8 = 3;
const EXIT_AUTH_OR_NETWORK: u8 = 4;

/// A failed command: what it says on standard error and what it exits with.
#[derive(Debug)]
pub struct CliError {
    pub exit: u8,
    /// The server's error code, or one of the command line's own.
    pub code: String,
    pub detail: String,
    /// The HTTP status of the answer, when the server's answer is what failed.
    pub status: Option<u16>,
    /// What was already done when the failure came after a write.
    partial: Option<Partial>,
}

/// The writes that succeeded before the command failed.
#[derive(Debug, Serialize)]
struct Partial {
    /// The item that was written.
    id: i64,
    done: Vec<PlannedWrite>,
}

impl CliError {
    fn new(exit: u8, code: &str, detail: impl Into<String>) -> Self {
        Self {
            exit,
            code: code.to_owned(),
            detail: detail.into(),
            status: None,
            partial: None,
        }
    }

    /// This failure as one that came after the writes `done` to item `id`. With nothing done it
    /// stays as it is.
    pub fn after(self, id: i64, done: Vec<PlannedWrite>) -> Self {
        Self {
            partial: (!done.is_empty()).then_some(Partial { id, done }),
            ..self
        }
    }

    /// An argument or a value that is not acceptable.
    pub fn validation(detail: impl Into<String>) -> Self {
        Self::new(EXIT_USAGE, "validation", detail)
    }

    /// A config or token file, or a token, that cannot be used.
    pub fn config(detail: impl Into<String>) -> Self {
        Self::new(EXIT_USAGE, "config", detail)
    }

    /// A server that could not be reached or did not answer in full.
    pub fn network(detail: impl Into<String>) -> Self {
        Self::new(EXIT_AUTH_OR_NETWORK, "network", detail)
    }

    /// An answer that is not what the API gives.
    pub fn unexpected_answer(detail: impl Into<String>) -> Self {
        Self::new(EXIT_ERROR, "unexpected_answer", detail)
    }

    /// Output or a file that could not be read or written.
    pub fn io(detail: impl Into<String>) -> Self {
        Self::new(EXIT_ERROR, "io", detail)
    }

    /// A tag name that no tag has.
    pub fn unknown_tag(name: &str) -> Self {
        Self::new(
            EXIT_NOT_FOUND,
            "unknown_tag",
            format!("there is no tag '{name}'"),
        )
    }

    /// A picture id that the server's library does not have.
    pub fn unknown_picture(id: &str) -> Self {
        Self::new(
            EXIT_NOT_FOUND,
            "unknown_picture",
            format!("there is no picture '{id}'; find one with 'pinv pictures'"),
        )
    }

    /// A deletion that could not ask and was not given `--yes`.
    pub fn confirmation_required() -> Self {
        Self::new(
            EXIT_USAGE,
            "confirmation_required",
            "deleting needs --yes with --json or without a terminal",
        )
    }

    /// A deletion that was declined when asked.
    pub fn cancelled() -> Self {
        Self::new(EXIT_ERROR, "cancelled", "nothing was deleted")
    }

    /// Writes the error to standard error.
    pub fn report(&self, format: Format) {
        // Nowhere is left to report that standard error is gone.
        let _ = writeln!(std::io::stderr().lock(), "{}", self.rendered(format));
    }

    fn rendered(&self, format: Format) -> String {
        #[derive(Serialize)]
        struct Report<'a> {
            code: &'a str,
            detail: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            status: Option<u16>,
            #[serde(flatten)]
            partial: Option<&'a Partial>,
        }

        match format {
            Format::Json => json_text(&Report {
                code: &self.code,
                detail: &self.detail,
                status: self.status,
                partial: self.partial.as_ref(),
            }),
            Format::Text => {
                let status = self
                    .status
                    .map(|status| format!(" (HTTP {status})"))
                    .unwrap_or_default();
                let mut text = format!("error: {}{status}", escape_line(&self.detail));
                if let Some(Partial { id, done }) = &self.partial {
                    text.push_str(&format!("\nbut item #{id} was written; already done:"));
                    for write in done {
                        text.push_str(&format!("\n{write}"));
                    }
                }
                text
            }
        }
    }
}

/// The error's message, then what caused it, which `reqwest` leaves out of its own.
fn with_causes(error: &ClientError) -> String {
    let mut text = error.to_string();
    // The message already includes the source `ClientError` has, so this starts below it.
    let mut cause = error.source().and_then(Error::source);
    while let Some(error) = cause {
        text.push_str(&format!(": {error}"));
        cause = error.source();
    }
    text
}

fn exit_for_status(status: u16) -> u8 {
    match status {
        401 | 403 => EXIT_AUTH_OR_NETWORK,
        404 => EXIT_NOT_FOUND,
        _ => EXIT_ERROR,
    }
}

impl From<ClientError> for CliError {
    fn from(error: ClientError) -> Self {
        match error {
            ClientError::InvalidBaseUrl(_) => Self::validation(error.to_string()),
            ClientError::Http(_) | ClientError::Stalled => Self::network(with_causes(&error)),
            ClientError::InvalidJson(_)
            | ClientError::TooLarge { .. }
            | ClientError::UnexpectedType { .. }
            | ClientError::UnknownEnd => Self::unexpected_answer(error.to_string()),
            ClientError::Problem { status, problem } => Self {
                exit: match status {
                    400 | 422 => EXIT_USAGE,
                    _ => exit_for_status(status),
                },
                code: problem.code,
                detail: problem.detail,
                status: Some(status),
                partial: None,
            },
            ClientError::UnexpectedStatus { status, body } => {
                let detail = match body.trim() {
                    "" => "the server answered without saying why".to_owned(),
                    said => format!("unexpected answer from the server: {said}"),
                };
                Self {
                    exit: exit_for_status(status),
                    status: Some(status),
                    ..Self::unexpected_answer(detail)
                }
            }
        }
    }
}

impl From<ValidationError> for CliError {
    fn from(error: ValidationError) -> Self {
        Self::validation(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use prince_inventory_client::InventoryClient;

    use super::*;

    fn exit_of(error: ClientError) -> u8 {
        CliError::from(error).exit
    }

    #[test]
    fn an_error_is_reported_with_its_status_and_nothing_raw() {
        let error = CliError {
            status: Some(409),
            ..CliError::validation("no\u{1b}[2J\u{202e}")
        };

        assert_eq!(
            error.rendered(Format::Text),
            r"error: no\u{1b}[2J\u{202e} (HTTP 409)"
        );
        let json = error.rendered(Format::Json);
        assert!(!json.contains('\u{202e}'), "{json}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap(),
            serde_json::json!({"code": "validation", "detail": "no\u{1b}[2J\u{202e}", "status": 409})
        );
    }

    #[test]
    fn maps_client_errors_to_exit_codes() {
        assert_eq!(
            exit_of(ClientError::InvalidBaseUrl("bad".to_owned())),
            EXIT_USAGE
        );
        assert_eq!(
            exit_of(ClientError::UnexpectedStatus {
                status: 401,
                body: String::new(),
            }),
            EXIT_AUTH_OR_NETWORK
        );
        assert_eq!(
            exit_of(ClientError::UnexpectedStatus {
                status: 403,
                body: String::new(),
            }),
            EXIT_AUTH_OR_NETWORK
        );
        assert_eq!(
            exit_of(ClientError::UnexpectedStatus {
                status: 404,
                body: String::new(),
            }),
            EXIT_NOT_FOUND
        );
        assert_eq!(
            exit_of(ClientError::UnexpectedStatus {
                status: 503,
                body: String::new(),
            }),
            EXIT_ERROR
        );
        assert_eq!(exit_of(ClientError::Stalled), EXIT_AUTH_OR_NETWORK);
    }

    #[test]
    fn maps_problem_answers_to_exit_codes() {
        for (status, exit) in [
            (401, EXIT_AUTH_OR_NETWORK),
            (403, EXIT_AUTH_OR_NETWORK),
            (404, EXIT_NOT_FOUND),
            (400, EXIT_USAGE),
            (422, EXIT_USAGE),
            (409, EXIT_ERROR),
            (500, EXIT_ERROR),
        ] {
            let problem = serde_json::from_value(serde_json::json!({
                "type": "about:blank", "title": "t", "status": status, "detail": "d", "code": "c"
            }))
            .unwrap();
            let error = ClientError::Problem { status, problem };
            let error = CliError::from(error);
            assert_eq!(
                (error.exit, error.code.as_str(), error.status),
                (exit, "c", Some(status))
            );
        }
    }

    /// How a health check fails when the server sends `answer` and hangs up.
    async fn failure_after(answer: &'static str) -> (u8, String) {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                let mut connection = connection.unwrap();
                let _ = connection.read(&mut [0; 4096]);
                let _ = connection.write_all(answer.as_bytes());
            }
        });
        let client = InventoryClient::new(url, None).unwrap();
        let error = CliError::from(client.health().await.unwrap_err());
        (error.exit, error.code)
    }

    #[tokio::test]
    async fn an_answer_cut_short_is_a_network_error_and_a_wrong_one_is_not() {
        let network = (EXIT_AUTH_OR_NETWORK, "network".to_owned());
        let unexpected = (EXIT_ERROR, "unexpected_answer".to_owned());

        assert_eq!(failure_after("").await, network);
        assert_eq!(
            failure_after("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"status\":").await,
            network
        );
        assert_eq!(
            failure_after("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nnot").await,
            unexpected
        );
        assert_eq!(
            failure_after("HTTP/1.1 200 OK\r\nContent-Length: 999999999999\r\n\r\n{").await,
            unexpected
        );
    }
}
