use std::io::{BufRead, IsTerminal};
use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use prince_inventory_server::service::{self, Service};
use prince_inventory_server::sign_in::new_setup_token;
use prince_inventory_server::{
    ConnectionLimits, DEFAULT_MAX_IMPORT_BYTES, DEFAULT_MAX_UPLOAD_BYTES, PublicUrl, ServerOptions,
    build_router, db, openapi_document, serve,
};
use sqlx::SqlitePool;
use sqlx::migrate::MigrateError;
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
        global = true,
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

    /// The most bytes an archive to restore can have, as sent and as unpacked.
    #[arg(
        long,
        env = "PRINCE_INVENTORY_MAX_IMPORT_BYTES",
        default_value_t = DEFAULT_MAX_IMPORT_BYTES
    )]
    max_import_bytes: u64,

    /// A URL the server is reached by, so that it answers to that host name besides `localhost`
    /// and IP addresses; repeat it, or separate several with commas. Passkeys work at it only if it
    /// is `https` and has the port that browsers use.
    #[arg(
        long = "public-url",
        env = "PRINCE_INVENTORY_PUBLIC_URL",
        value_name = "URL",
        value_delimiter = ','
    )]
    public_urls: Vec<PublicUrl>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print the OpenAPI description of the API and exit, without touching any file.
    Openapi,
    /// Set a person's new password, read from the terminal or standard input, turn their codes
    /// off, remove their passkeys and end every session.
    ResetPassword {
        /// Who it is for; may be left out while only one person can sign in.
        name: Option<String>,
    },
    /// Remove a person: their password, codes, passkeys, sessions and API keys are deleted.
    RemovePerson { name: String },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    match args.command {
        Some(Command::Openapi) => {
            println!("{}", openapi_document().to_pretty_json()?);
            return Ok(());
        }
        Some(Command::ResetPassword { name }) => {
            return reset_password(&args.database_url, name.as_deref()).await;
        }
        Some(Command::RemovePerson { name }) => {
            return remove_person(&args.database_url, &name).await;
        }
        None => {}
    }

    // The warnings of rmcp and the messages of webauthn-rs quote what a client sent.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,rmcp=error,webauthn_rs=off")),
        )
        .init();

    let pool = db::connect_sqlite(&args.database_url).await?;
    migrate(&pool, &args.database_url).await?;
    let service = Service::open(pool.clone(), args.attachments_dir)
        // `main` would print the error's Debug form.
        .map_err(|error| error.to_string())?;
    service.sweep_attachments().await?;
    set_password_from_environment(&service).await?;
    let has_password = service.has_password().await;
    let setup_token = if has_password.map_err(|error| error.to_string())? {
        None
    } else {
        Some(new_setup_token()?)
    };
    let listener = TcpListener::bind(args.bind).await?;
    let local_addr = listener.local_addr()?;
    if let Some(token) = &setup_token {
        // Not through `tracing`, so that no log filter hides it.
        eprintln!(
            "No password is set. Set one at POST http://{local_addr}/api/v1/auth/setup \
             with your name, a password and this setup token: {token}"
        );
    }
    tracing::info!(%local_addr, "prince-inventory server listening");

    let options = ServerOptions {
        max_upload_bytes: args.max_upload_bytes,
        max_import_bytes: args.max_import_bytes,
        setup_token,
        public_urls: args.public_urls,
    };
    let router = build_router(service, options);
    let limits = ConnectionLimits::default();
    serve(listener, router, limits, shutdown_signal()).await;
    pool.close().await;

    Ok(())
}

/// [`db::copy_before_upgrade`] and [`db::migrate`], with a sentence for why they failed.
async fn migrate(pool: &SqlitePool, database_url: &str) -> Result<(), String> {
    // Held over the migration, so that a second process neither spoils the copy nor replaces it
    // with one of the upgraded database.
    let _lock = db::lock_upgrade(pool).await.map_err(|error| {
        format!(
            "cannot lock the database {database_url}, so it is not upgraded: {error}; \
                 free disk space or make its folder writable, then start again"
        )
    })?;
    let copy = db::copy_before_upgrade(pool).await.map_err(|error| {
        format!(
            "cannot copy the database {database_url} before upgrading it, so it is unchanged: \
             {error}; free disk space or make its folder writable, then start again"
        )
    })?;
    if let Some(copy) = copy {
        tracing::info!(copy = %copy.display(), "copied the database before upgrading it");
    }
    db::migrate(pool).await.map_err(|error| match error {
        MigrateError::VersionMissing(_) => format!(
            "the database {database_url} was made by a newer version of prince-inventory; \
             run that version, or restore a copy (.before-NNNN beside it) or a backup made before \
             the upgrade"
        ),
        error => format!("cannot update the database {database_url}: {error}"),
    })
}

/// Makes a person named `admin` with the password of [`ADMIN_PASSWORD_VARIABLE`]; once a
/// password is set, the variable is ignored.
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

/// The database of a server, which a command on the server changes while the server runs.
async fn open_database(database_url: &str) -> Result<SqlitePool, String> {
    let pool = db::connect_existing_sqlite(database_url)
        .await
        // `main` would print the error's Debug form.
        .map_err(|error| format!("cannot open the database {database_url}: {error}"))?;
    migrate(&pool, database_url).await?;
    Ok(pool)
}

async fn reset_password(
    database_url: &str,
    name: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let pool = open_database(database_url).await?;
    let person = service::person_to_reset(&pool, name)
        .await
        .map_err(|error| error.to_string())?;
    match &person {
        Some(person) => println!("Replacing the password of {}.", visible(person)),
        None => println!("Nobody has a password yet: making a person named admin."),
    }
    let password = read_new_password()?;
    // The name just shown, so that another person joining meanwhile changes nothing.
    let reset = service::reset_password(&pool, person.as_deref(), &password)
        .await
        .map_err(|error| error.to_string())?;
    pool.close().await;

    let person = visible(&reset.person);
    println!(
        "The password of {person} is reset, codes are off, passkeys are removed and every session \
         has ended."
    );
    if reset.api_keys.is_empty() {
        println!("There are no API keys of {person}.");
    } else {
        println!("These API keys of {person} still work:");
        for name in reset.api_keys {
            println!("  {}", visible(&name));
        }
    }
    println!("These are the people; remove anyone you do not know:");
    for name in reset.people {
        println!("  {}", visible(&name));
    }
    Ok(())
}

async fn remove_person(database_url: &str, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    let pool = open_database(database_url).await?;
    let removed = service::remove_person_named(&pool, name)
        .await
        .map_err(|error| error.to_string())?;
    pool.close().await;
    println!("{} is removed.", visible(&removed));
    Ok(())
}

/// `name` with what would hide it, or move the cursor, written out, as in `\u{200b}`.
fn visible(name: &str) -> String {
    let escaped = name.escape_debug().to_string();
    escaped.replace("\\'", "'").replace("\\\"", "\"")
}

/// Asks twice on a terminal; otherwise takes one line, without its line ending.
fn read_new_password() -> Result<String, Box<dyn std::error::Error>> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        let password = rpassword::prompt_password("New password: ")?;
        if rpassword::prompt_password("The same again: ")? != password {
            return Err("the two passwords differ".into());
        }
        return Ok(password);
    }
    let mut line = String::new();
    stdin.lock().read_line(&mut line)?;
    if let Some(rest) = line.strip_suffix('\n') {
        let length = rest.strip_suffix('\r').unwrap_or(rest).len();
        line.truncate(length);
    }
    Ok(line)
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
