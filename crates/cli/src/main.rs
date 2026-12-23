mod output;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use prince_inventory_client::{ClientError, InventoryClient};

pub const EXIT_ERROR: u8 = 1;
pub const EXIT_USAGE: u8 = 2;
pub const EXIT_NOT_FOUND: u8 = 3;
pub const EXIT_AUTH_OR_NETWORK: u8 = 4;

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
    let token = match load_token(cli.token_file.as_deref()) {
        Ok(token) => token,
        Err(msg) => {
            eprintln!("error: {}", output::escape_line(&msg));
            return ExitCode::from(EXIT_USAGE);
        }
    };

    match run(cli, token).await {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, msg)) => {
            eprintln!("error: {}", output::escape_line(&msg));
            ExitCode::from(code)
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

fn exit_code_for(err: &ClientError) -> u8 {
    match err {
        ClientError::InvalidBaseUrl(_) => EXIT_USAGE,
        ClientError::Http(e) if e.is_decode() => EXIT_ERROR,
        ClientError::Http(_) => EXIT_AUTH_OR_NETWORK,
        ClientError::Problem {
            status: 400 | 422, ..
        } => EXIT_USAGE,
        ClientError::Problem { status, .. } | ClientError::UnexpectedStatus { status, .. } => {
            match status {
                401 | 403 => EXIT_AUTH_OR_NETWORK,
                404 => EXIT_NOT_FOUND,
                _ => EXIT_ERROR,
            }
        }
    }
}

async fn run(cli: Cli, token: Option<String>) -> Result<(), (u8, String)> {
    let client = InventoryClient::new(&cli.url, token)
        .map_err(|err| (exit_code_for(&err), err.to_string()))?;

    match cli.command {
        Command::Status => {
            let health = client
                .health()
                .await
                .map_err(|err| (exit_code_for(&err), err.to_string()))?;
            if cli.json {
                println!("{}", output::json_text(&health));
            } else {
                println!(
                    "{} (v{})",
                    output::escape_line(&health.status),
                    output::escape_line(&health.version)
                );
            }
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

    #[test]
    fn maps_client_errors_to_exit_codes() {
        assert_eq!(
            exit_code_for(&ClientError::InvalidBaseUrl("bad".to_owned())),
            EXIT_USAGE
        );
        assert_eq!(
            exit_code_for(&ClientError::UnexpectedStatus {
                status: 401,
                body: String::new(),
            }),
            EXIT_AUTH_OR_NETWORK
        );
        assert_eq!(
            exit_code_for(&ClientError::UnexpectedStatus {
                status: 403,
                body: String::new(),
            }),
            EXIT_AUTH_OR_NETWORK
        );
        assert_eq!(
            exit_code_for(&ClientError::UnexpectedStatus {
                status: 404,
                body: String::new(),
            }),
            EXIT_NOT_FOUND
        );
        assert_eq!(
            exit_code_for(&ClientError::UnexpectedStatus {
                status: 503,
                body: String::new(),
            }),
            EXIT_ERROR
        );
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
            assert_eq!(exit_code_for(&error), exit, "{status}");
        }
    }

    #[tokio::test]
    async fn maps_http_decode_and_network_errors_to_exit_codes() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 3\r\nConnection: close\r\n\r\nnot",
            );
        });

        let client = InventoryClient::new(format!("http://{addr}"), None).unwrap();
        let decode_err = client.health().await.unwrap_err();
        server.join().unwrap();
        assert_eq!(exit_code_for(&decode_err), EXIT_ERROR);

        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_addr = closed.local_addr().unwrap();
        drop(closed);

        let unreachable = InventoryClient::new(format!("http://{closed_addr}"), None).unwrap();
        let net_err = unreachable.health().await.unwrap_err();
        assert_eq!(exit_code_for(&net_err), EXIT_AUTH_OR_NETWORK);
    }
}
