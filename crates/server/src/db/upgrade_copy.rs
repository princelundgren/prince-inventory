//! The copy of the database taken before an upgrade changes it, for going back to the version
//! that made it.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use sqlx::SqlitePool;

/// How many copies stay beside the database, the newest one included.
const KEPT_COPIES: usize = 3;

/// Waits until no other process is upgrading the database, and keeps others out until the file is
/// dropped. `None` for a database in memory.
///
/// # Errors
///
/// Fails if the lock file beside the database cannot be made or locked.
pub async fn lock_upgrade(pool: &SqlitePool) -> Result<Option<File>, sqlx::Error> {
    let Some(database) = database_file(pool).await? else {
        return Ok(None);
    };
    let mut path = database.into_os_string();
    path.push(".upgrade-lock");
    let mut open = OpenOptions::new();
    open.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let file = open.open(path)?;
    file.lock()?;
    Ok(Some(file))
}

/// Copies the database to `<database>.before-NNNN`, where `NNNN` is the first migration about to be
/// applied, and deletes copies beyond the kept ones. Returns the new copy's path, or `None` for a
/// database that is new, up to date, in memory or made by a newer version.
///
/// # Errors
///
/// Fails if the copy cannot be completed, and the database must then not be migrated. A failure to
/// delete an older copy is only logged.
pub async fn copy_before_upgrade(pool: &SqlitePool) -> Result<Option<PathBuf>, sqlx::Error> {
    let Some(database) = database_file(pool).await? else {
        return Ok(None);
    };
    let Some(next) = first_pending_migration(pool).await? else {
        return Ok(None);
    };
    let copy = copy_path(&database, next);
    write_copy(pool, &copy).await?;
    if let Err(error) = delete_old_copies(&database, next) {
        tracing::warn!(%error, "cannot delete older copies of the database");
    }
    Ok(Some(copy))
}

/// The database's file, or `None` for one in memory. SQLite is asked, since a URL can name a file
/// that exists and still mean a database in memory.
async fn database_file(pool: &SqlitePool) -> Result<Option<PathBuf>, sqlx::Error> {
    let file: String =
        sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name = 'main'")
            .fetch_one(pool)
            .await?;
    Ok((!file.is_empty()).then(|| file.into()))
}

/// The first migration this version would apply to a database that an earlier one has set up.
async fn first_pending_migration(pool: &SqlitePool) -> Result<Option<i64>, sqlx::Error> {
    let has_history: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = '_sqlx_migrations')",
    )
    .fetch_one(pool)
    .await?;
    if !has_history {
        return Ok(None);
    }
    let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_all(pool)
        .await?;
    let migrator = sqlx::migrate!();
    let made_by_newer = applied
        .iter()
        .any(|&version| !migrator.version_exists(version));
    if applied.is_empty() || made_by_newer {
        return Ok(None);
    }
    Ok(migrator
        .iter()
        .map(|migration| migration.version)
        .find(|version| !applied.contains(version)))
}

fn copy_path(database: &Path, next: i64) -> PathBuf {
    let mut path = database.as_os_str().to_owned();
    path.push(format!(".before-{next:04}"));
    path.into()
}

/// Writes under a temporary name first, since an interrupted `VACUUM INTO` leaves a broken file.
async fn write_copy(pool: &SqlitePool, copy: &Path) -> Result<(), sqlx::Error> {
    let mut unfinished = copy.as_os_str().to_owned();
    unfinished.push(".tmp");
    let unfinished = PathBuf::from(unfinished);
    match fs::remove_file(&unfinished) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    create_private(&unfinished)?;
    let filled = fill_and_rename(pool, &unfinished, copy).await;
    if let Err(error) = filled {
        // It can be large, and a full disk is the likely reason.
        if let Err(error) = fs::remove_file(&unfinished) {
            tracing::warn!(%error, "cannot remove the unfinished copy of the database");
        }
        return Err(error);
    }
    // The new name must survive a power cut that follows the migration.
    #[cfg(unix)]
    if let Some(directory) = copy.parent() {
        File::open(directory)?.sync_all()?;
    }
    Ok(())
}

async fn fill_and_rename(
    pool: &SqlitePool,
    unfinished: &Path,
    copy: &Path,
) -> Result<(), sqlx::Error> {
    let target = unfinished.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the path is not valid UTF-8")
    })?;
    // `VACUUM INTO` accepts the file only while it is empty, and keeps its mode.
    sqlx::query("VACUUM INTO ?")
        .bind(target)
        .execute(pool)
        .await?;
    fs::rename(unfinished, copy)?;
    Ok(())
}

fn create_private(path: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?;
    Ok(())
}

fn delete_old_copies(database: &Path, just_made: i64) -> io::Result<()> {
    let (Some(directory), Some(name)) = (database.parent(), database.file_name()) else {
        return Ok(());
    };
    let prefix = format!("{}.before-", name.to_string_lossy());
    let mut older = Vec::new();
    for entry in fs::read_dir(directory)? {
        let file_name = entry?.file_name();
        let number = file_name
            .to_str()
            .and_then(|file_name| file_name.strip_prefix(&prefix))
            .and_then(|suffix| suffix.parse::<i64>().ok());
        // A hand-named `before-5` is not the `before-0005` that would be deleted for it.
        if let Some(number) = number
            && number != just_made
            && copy_path(database, number).file_name() == Some(file_name.as_os_str())
        {
            older.push(number);
        }
    }
    for number in copies_to_delete(older, just_made) {
        fs::remove_file(copy_path(database, number))?;
    }
    Ok(())
}

/// Which of the other copies to delete, so that at most [`KEPT_COPIES`] stay, counting the one just
/// made. `others` are their migration numbers, in no particular order; `just_made` is never among
/// them, and can be lower than some, after going back to a much older copy.
fn copies_to_delete(mut others: Vec<i64>, just_made: i64) -> Vec<i64> {
    // Those numbered above it hold the data of a version that was gone back from.
    others.sort_by_key(|&number| (number > just_made, number.abs_diff(just_made)));
    others.split_off(others.len().min(KEPT_COPIES - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    struct Database {
        directory: tempfile::TempDir,
        pool: SqlitePool,
    }

    /// A database as the version whose last migration is `last` left it.
    async fn database_at(last: i64) -> Database {
        let directory = tempfile::tempdir().unwrap();
        let url = format!(
            "sqlite://{}",
            directory.path().join("inventory.db").display()
        );
        let pool = db::connect_sqlite(&url).await.unwrap();
        sqlx::migrate!().run_to(last, &pool).await.unwrap();
        Database { directory, pool }
    }

    impl Database {
        fn file(&self, name: &str) -> PathBuf {
            self.directory.path().join(name)
        }

        fn copies(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.directory.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|name| name.contains(".before-"))
                .collect();
            names.sort();
            names
        }
    }

    #[tokio::test]
    async fn an_upgrade_is_preceded_by_a_copy_of_the_old_database() {
        let database = database_at(6).await;

        let copy = copy_before_upgrade(&database.pool).await.unwrap().unwrap();

        assert_eq!(database.copies(), ["inventory.db.before-0007"]);
        let url = format!("sqlite://{}", copy.display());
        let copied = db::connect_existing_sqlite(&url).await.unwrap();
        let last: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&copied)
            .await
            .unwrap();
        assert_eq!(last, 6);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_copy_is_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let database = database_at(6).await;

        let copy = copy_before_upgrade(&database.pool).await.unwrap().unwrap();

        let mode = fs::metadata(copy).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[tokio::test]
    async fn a_new_or_up_to_date_database_is_not_copied() {
        let new = database_at(0).await;
        let directory = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", directory.path().join("fresh.db").display());
        let fresh = db::connect_sqlite(&url).await.unwrap();
        let memory = db::connect_sqlite("sqlite::memory:").await.unwrap();
        let current = database_at(i64::MAX).await;

        assert!(copy_before_upgrade(&new.pool).await.unwrap().is_none());
        assert!(copy_before_upgrade(&fresh).await.unwrap().is_none());
        assert!(copy_before_upgrade(&memory).await.unwrap().is_none());
        assert!(copy_before_upgrade(&current.pool).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_database_in_memory_leaves_a_file_of_its_name_alone() {
        let database = database_at(6).await;
        let url = format!(
            "sqlite://{}?mode=memory",
            database.file("inventory.db").display()
        );
        let memory = db::connect_sqlite(&url).await.unwrap();

        assert!(lock_upgrade(&memory).await.unwrap().is_none());
        assert!(copy_before_upgrade(&memory).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_database_from_a_newer_version_is_not_copied() {
        let database = database_at(6).await;
        sqlx::query("UPDATE _sqlx_migrations SET version = 9999 WHERE version = 6")
            .execute(&database.pool)
            .await
            .unwrap();

        assert!(copy_before_upgrade(&database.pool).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_copy_that_cannot_be_written_is_an_error() {
        let database = database_at(6).await;
        fs::create_dir(database.file("inventory.db.before-0007.tmp")).unwrap();

        assert!(copy_before_upgrade(&database.pool).await.is_err());
        assert!(!database.file("inventory.db.before-0007").exists());
    }

    #[tokio::test]
    async fn a_copy_that_fails_leaves_no_unfinished_file() {
        let database = database_at(6).await;
        let in_the_way = database.file("inventory.db.before-0007");
        fs::create_dir(&in_the_way).unwrap();
        fs::write(in_the_way.join("file"), "").unwrap();

        assert!(copy_before_upgrade(&database.pool).await.is_err());
        assert!(!database.file("inventory.db.before-0007.tmp").exists());
    }

    #[tokio::test]
    async fn the_upgrade_lock_keeps_a_second_process_out_until_dropped() {
        let database = database_at(6).await;
        let path = database.file("inventory.db.upgrade-lock");

        let lock = lock_upgrade(&database.pool).await.unwrap();
        let second = File::open(path).unwrap();

        assert!(second.try_lock().is_err());
        drop(lock);
        assert!(second.try_lock().is_ok());
    }

    #[tokio::test]
    async fn a_hand_named_copy_is_left_alone() {
        let database = database_at(6).await;
        for name in ["5", "0001", "0002", "0003"] {
            fs::write(database.file(&format!("inventory.db.before-{name}")), "").unwrap();
        }

        copy_before_upgrade(&database.pool).await.unwrap();

        assert_eq!(
            database.copies(),
            [
                "inventory.db.before-0002",
                "inventory.db.before-0003",
                "inventory.db.before-0007",
                "inventory.db.before-5"
            ]
        );
    }

    #[tokio::test]
    async fn a_retry_replaces_the_copy_and_what_an_interrupted_one_left() {
        let database = database_at(6).await;
        fs::write(database.file("inventory.db.before-0007"), "stale").unwrap();
        fs::write(database.file("inventory.db.before-0007.tmp"), "half").unwrap();

        copy_before_upgrade(&database.pool).await.unwrap();

        assert_eq!(database.copies(), ["inventory.db.before-0007"]);
        assert_ne!(
            fs::read(database.file("inventory.db.before-0007")).unwrap(),
            b"stale"
        );
    }

    #[tokio::test]
    async fn only_three_copies_stay_and_the_new_one_is_among_them() {
        let database = database_at(6).await;
        for older in ["0003", "0005", "0008", "0009"] {
            fs::write(database.file(&format!("inventory.db.before-{older}")), "").unwrap();
        }

        copy_before_upgrade(&database.pool).await.unwrap();

        let copies = database.copies();
        assert_eq!(copies.len(), 3, "{copies:?}");
        assert!(
            copies.contains(&"inventory.db.before-0007".to_owned()),
            "{copies:?}"
        );
    }

    #[test]
    fn copies_from_a_version_gone_back_from_are_deleted_first() {
        assert_eq!(copies_to_delete(vec![13, 7, 10], 8), [13]);
        assert_eq!(copies_to_delete(vec![10, 3, 13, 5], 8), [10, 13]);
        assert!(copies_to_delete(vec![5], 8).is_empty());
    }
}
