mod connection;
mod error;
mod output;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::connection::ConnectionOptions;
use crate::error::CliError;
use crate::output::Format;

#[derive(Debug, Parser)]
#[command(name = "pinv", version, about = "CLI client for Prince Inventory")]
struct Cli {
    #[command(flatten)]
    connection: ConnectionOptions,

    #[arg(long, global = true, help = "Emit machine-readable JSON output")]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check server health and version
    Status,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let format = if cli.json { Format::Json } else { Format::Text };
    match run(cli, format).await {
        Ok(code) => code,
        Err(error) => {
            error.report(format);
            ExitCode::from(error.exit)
        }
    }
}

async fn run(cli: Cli, format: Format) -> Result<ExitCode, CliError> {
    match cli.command {
        Command::Status => {
            let client = connection::client(&cli.connection)?;
            let health = client.health().await?;
            let text = match format {
                Format::Json => output::json_text(&health),
                Format::Text => format!(
                    "{} (v{})",
                    output::escape_line(&health.status),
                    output::escape_line(&health.version)
                ),
            };
            output::print(&text)?;
            Ok(if health.status == "ok" {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_with_global_flags() {
        let cli =
            Cli::try_parse_from(["pinv", "--json", "--url", "http://localhost:9000", "status"])
                .unwrap();
        assert!(cli.json);
        assert_eq!(cli.connection.url.as_deref(), Some("http://localhost:9000"));
        assert!(matches!(cli.command, Command::Status));
    }

    #[test]
    fn rejects_raw_token_argv_flag() {
        assert!(Cli::try_parse_from(["pinv", "--token", "pinv_secret", "status"]).is_err());
    }
}
