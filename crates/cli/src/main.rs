mod error;
mod output;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use prince_inventory_client::InventoryClient;

use crate::error::CliError;
use crate::output::Format;

#[derive(Debug, Parser)]
#[command(name = "pinv", version, about = "CLI client for Prince Inventory")]
struct Cli {
    #[arg(
        long,
        env = "PINV_URL",
        default_value = "http://127.0.0.1:8080",
        global = true
    )]
    url: String,

    #[arg(
        long,
        global = true,
        help = "Read bearer token from a file instead of PINV_TOKEN"
    )]
    token_file: Option<PathBuf>,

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
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error.report(format);
            ExitCode::from(error.exit)
        }
    }
}

fn validate_token(trimmed: &str, source: &str) -> Result<String, String> {
    if trimmed.bytes().any(|b| !b.is_ascii_graphic()) {
        return Err(format!(
            "{source} must contain a single-line token of visible ASCII characters"
        ));
    }
    Ok(trimmed.to_owned())
}

fn load_token(token_file: Option<&Path>) -> Result<Option<String>, String> {
    load_token_from(token_file, std::env::var("PINV_TOKEN"))
}

fn load_token_from(
    token_file: Option<&Path>,
    env_token: Result<String, std::env::VarError>,
) -> Result<Option<String>, String> {
    if let Some(path) = token_file {
        let contents = fs::read_to_string(path)
            .map_err(|err| format!("failed to read token file '{}': {err}", path.display()))?;
        let trimmed = contents.trim();
        if trimmed.is_empty() {
            return Err(format!("token file '{}' is empty", path.display()));
        }
        return validate_token(trimmed, &format!("token file '{}'", path.display())).map(Some);
    }

    match env_token {
        Ok(val) => {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                validate_token(trimmed, "PINV_TOKEN").map(Some)
            }
        }
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err("PINV_TOKEN contains invalid UTF-8".to_owned())
        }
    }
}

async fn run(cli: Cli, format: Format) -> Result<(), CliError> {
    let token = load_token(cli.token_file.as_deref()).map_err(CliError::config)?;
    let client = InventoryClient::new(&cli.url, token)?;

    match cli.command {
        Command::Status => {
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
        }
    }

    Ok(())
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
        assert_eq!(cli.url, "http://localhost:9000");
        assert!(matches!(cli.command, Command::Status));
    }

    #[test]
    fn rejects_raw_token_argv_flag() {
        assert!(Cli::try_parse_from(["pinv", "--token", "pinv_secret", "status"]).is_err());
    }

    #[test]
    fn loads_token_from_file_and_rejects_empty() {
        struct TempFile(PathBuf);
        impl Drop for TempFile {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }

        let path = std::env::temp_dir().join(format!("pinv-token-test-{}", std::process::id()));
        let _cleanup = TempFile(path.clone());
        fs::write(&path, "  pinv_abc123\n").unwrap();
        assert_eq!(
            load_token(Some(&path)).unwrap().as_deref(),
            Some("pinv_abc123")
        );

        fs::write(&path, "  \n").unwrap();
        assert!(load_token_from(Some(&path), Err(std::env::VarError::NotPresent)).is_err());

        fs::write(&path, "pinv_abc\nsecond_line\n").unwrap();
        let err = load_token_from(Some(&path), Err(std::env::VarError::NotPresent)).unwrap_err();
        assert!(!err.contains("pinv_abc"));

        let missing = path.with_extension("missing");
        assert!(load_token_from(Some(&missing), Err(std::env::VarError::NotPresent)).is_err());

        assert_eq!(
            load_token_from(None, Ok("  pinv_env  ".to_owned()))
                .unwrap()
                .as_deref(),
            Some("pinv_env")
        );
        assert_eq!(load_token_from(None, Ok("   ".to_owned())).unwrap(), None);
        assert_eq!(
            load_token_from(None, Err(std::env::VarError::NotPresent)).unwrap(),
            None
        );
        assert!(load_token_from(None, Err(std::env::VarError::NotUnicode("x".into()))).is_err());
        assert!(load_token_from(None, Ok("pinv_a pinv_b".to_owned())).is_err());
    }
}
