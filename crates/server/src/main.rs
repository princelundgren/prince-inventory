use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use prince_inventory_server::service::Service;
use prince_inventory_server::{DEFAULT_MAX_UPLOAD_BYTES, build_router, db, openapi_document};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

/// Read from the environment only: an option would show the password in process lists.
const ADMIN_PASSWORD_VARIABLE: &str = "PRINCE_INVENTORY_ADMIN_PASSWORD";

#[derive(Debug, Parser)]
#[command(
    name = "prince-inventory",
    version,
    about = "Self-hosted inventory server"
)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,

    #[arg(long, env = "PRINCE_INVENTORY_BIND", default_value = "127.0.0.1:8080")]
    bind: SocketAddr,

    #[arg(
        long,
        env = "PRINCE_INVENTORY_DATABASE_URL",
        default_value = "sqlite://prince-inventory.db"
    )]
    database_url: String,

    /// Where attachment files are kept; one server at a time can use it.
    #[arg(
        long,
        env = "PRINCE_INVENTORY_ATTACHMENTS_DIR",
        default_value = "attachments"
    )]
    attachments_dir: PathBuf,

    /// The largest file an upload can have.
    #[arg(
        long,
        env = "PRINCE_INVENTORY_MAX_UPLOAD_BYTES",
        default_value_t = DEFAULT_MAX_UPLOAD_BYTES
    )]
    max_upload_bytes: u64,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the OpenAPI description of the API and exit, without touching any file.
    Openapi,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    match args.command {
        Some(Command::Openapi) => {
            println!("{}", openapi_document().to_pretty_json()?);
            return Ok(());
        }
        None => {}
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let pool = db::connect_sqlite(&args.database_url).await?;
    db::migrate(&pool).await?;
    let service = Service::open(pool.clone(), args.attachments_dir)
        // `main` would print the error's Debug form.
        .map_err(|error| error.to_string())?;
    service.sweep_attachments().await?;
    set_password_from_environment(&service).await?;
    let listener = TcpListener::bind(args.bind).await?;
    let local_addr = listener.local_addr()?;
    tracing::info!(%local_addr, "prince-inventory server listening");

    axum::serve(listener, build_router(service, args.max_upload_bytes))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    pool.close().await;

    Ok(())
}

/// Sets the first password from [`ADMIN_PASSWORD_VARIABLE`]; once one is set, it is ignored.
async fn set_password_from_environment(service: &Service) -> Result<(), String> {
    let has_password = service.has_password().await;
    if has_password.map_err(|error| error.to_string())? {
        return Ok(());
    }
    let Some(value) = std::env::var_os(ADMIN_PASSWORD_VARIABLE) else {
        return Ok(());
    };
    let password = value
        .to_str()
        .ok_or_else(|| format!("{ADMIN_PASSWORD_VARIABLE} is not valid UTF-8"))?;
    service
        .set_first_password(password)
        .await
        .map_err(|error| format!("{ADMIN_PASSWORD_VARIABLE}: {error}"))?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %err, "failed to listen for Ctrl+C signal");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to listen for SIGTERM signal");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
