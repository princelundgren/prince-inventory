mod upgrade_copy;

use std::io;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use sqlx::SqlitePool;
use sqlx::migrate::MigrateError;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

use crate::token::new_label_code;

pub use upgrade_copy::{copy_before_upgrade, lock_upgrade};

/// Opens the database, creating it if it is missing. On Unix its files are made readable by their
/// owner only, and it fails if that cannot be done.
pub async fn connect_sqlite(database_url: &str) -> Result<SqlitePool, sqlx::Error> {
    connect(database_url, true).await
}

/// As [`connect_sqlite`], failing instead of creating a database that does not exist.
pub async fn connect_existing_sqlite(database_url: &str) -> Result<SqlitePool, sqlx::Error> {
    connect(database_url, false).await
}

async fn connect(database_url: &str, create: bool) -> Result<SqlitePool, sqlx::Error> {
    let options = SqliteConnectOptions::from_str(database_url)?
        .create_if_missing(create)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));

    let is_memory = is_in_memory(database_url);

    if !is_memory {
        let path = options.get_filename();
        make_private(path, create).map_err(|error| {
            let detail = format!("cannot make {} private: {error}", path.display());
            io::Error::new(error.kind(), detail)
        })?;
    }

    let mut pool_options = SqlitePoolOptions::new();
    if is_memory {
        pool_options = pool_options
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None);
    } else {
        pool_options = pool_options.max_connections(5);
    }

    let pool = pool_options.connect_with(options).await?;

    sqlx::query("SELECT 1").execute(&pool).await?;
    Ok(pool)
}

/// Splits the URL as `SqliteConnectOptions` does, which does not say what it made of it.
fn is_in_memory(database_url: &str) -> bool {
    let database = database_url
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:");
    let (name, query) = database.split_once('?').unwrap_or((database, ""));
    name == ":memory:"
        || url::form_urlencoded::parse(query.as_bytes())
            .any(|(key, value)| key == "mode" && value == "memory")
}

/// Sets mode 0600 on the database and on the side files it has; SQLite gives new ones the mode of
/// the database.
#[cfg(unix)]
fn make_private(path: &Path, create: bool) -> io::Result<()> {
    use std::fs::{self, OpenOptions, Permissions};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    // SQLite reads such a name as a URI, so the file it opens is not the one named here.
    if path.as_os_str().as_encoded_bytes().starts_with(b"file:") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "give a plain path, not a file: URI",
        ));
    }
    // An existing file is never opened here: closing it would drop the locks SQLite holds on it
    // elsewhere in this process.
    if create && !path.try_exists()? {
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(path)?;
    }
    let database = fs::canonicalize(path)?;
    if !fs::metadata(&database)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "it is not a regular file",
        ));
    }
    fs::set_permissions(&database, Permissions::from_mode(0o600))?;
    for suffix in ["-wal", "-shm"] {
        let mut side_file = database.clone().into_os_string();
        side_file.push(suffix);
        match fs::set_permissions(side_file, Permissions::from_mode(0o600)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn make_private(_path: &Path, _create: bool) -> io::Result<()> {
    Ok(())
}

/// Applies every embedded migration that the database does not have yet, and gives a label code
/// to each item without one.
pub async fn migrate(pool: &SqlitePool) -> Result<(), MigrateError> {
    sqlx::migrate!().run(pool).await?;
    Ok(assign_missing_codes(pool).await?)
}

/// SQL's `random()` is not used, since a code has to come from a secure source.
async fn assign_missing_codes(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let missing: Vec<i64> = sqlx::query_scalar("SELECT id FROM items WHERE code IS NULL")
        .fetch_all(&mut *tx)
        .await?;
    for id in missing {
        let code = new_label_code().map_err(io::Error::from)?;
        sqlx::query("UPDATE items SET code = ? WHERE id = ?")
            .bind(code.as_str())
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}
