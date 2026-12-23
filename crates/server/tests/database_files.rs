//! Who can read the database files.

#![cfg(unix)]

use std::fs::{self, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use prince_inventory_server::db;
use sqlx::SqlitePool;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn url(path: &Path) -> String {
    format!("sqlite://{}", path.display())
}

fn assert_invalid_input(refused: Result<SqlitePool, sqlx::Error>) {
    let error = refused.unwrap_err();
    assert!(
        matches!(&error, sqlx::Error::Io(io) if io.kind() == ErrorKind::InvalidInput),
        "{error:?}"
    );
}

/// The database file and the two files SQLite keeps beside it.
fn database_files(database: &Path) -> [PathBuf; 3] {
    ["", "-wal", "-shm"].map(|suffix| {
        let mut name = database.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    })
}

/// A database that anyone can read, with side files as a crash leaves them.
async fn readable_database(path: &Path) {
    let pool = db::connect_sqlite(&url(path)).await.unwrap();
    db::migrate(&pool).await.unwrap();
    pool.close().await;
    let [_, wal, shm] = database_files(path);
    fs::write(&wal, []).unwrap();
    fs::write(&shm, []).unwrap();
    for file in database_files(path) {
        fs::set_permissions(file, Permissions::from_mode(0o644)).unwrap();
    }
}

#[tokio::test]
async fn a_new_database_and_its_side_files_are_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.db");

    let pool = db::connect_sqlite(&url(&path)).await.unwrap();
    db::migrate(&pool).await.unwrap();

    for file in database_files(&path) {
        assert_eq!(mode(&file), 0o600, "{}", file.display());
    }
}

#[tokio::test]
async fn an_existing_database_is_made_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.db");
    readable_database(&path).await;

    let _pool = db::connect_sqlite(&url(&path)).await.unwrap();

    for file in database_files(&path) {
        assert_eq!(mode(&file), 0o600, "{}", file.display());
    }
}

#[tokio::test]
async fn a_database_behind_a_symlink_is_made_private() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target.db");
    let link = dir.path().join("inventory.db");
    readable_database(&target).await;
    symlink(&target, &link).unwrap();

    let _pool = db::connect_sqlite(&url(&link)).await.unwrap();

    for file in database_files(&target) {
        assert_eq!(mode(&file), 0o600, "{}", file.display());
    }
}

#[tokio::test]
async fn a_new_database_is_created_private_where_a_symlink_points() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target.db");
    let link = dir.path().join("inventory.db");
    symlink(&target, &link).unwrap();

    let _pool = db::connect_sqlite(&url(&link)).await.unwrap();

    assert_eq!(mode(&target), 0o600);
}

#[tokio::test]
async fn connecting_to_an_existing_database_creates_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.db");

    let refused = db::connect_existing_sqlite(&url(&path)).await;

    assert!(refused.is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn an_existing_database_opened_without_creating_is_made_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.db");
    readable_database(&path).await;

    let _pool = db::connect_existing_sqlite(&url(&path)).await.unwrap();

    assert_eq!(mode(&path), 0o600);
}

#[tokio::test]
async fn an_in_memory_database_makes_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let by_mode = url(&dir.path().join("inventory.db")) + "?cache=shared&mode=memory";

    for memory in ["sqlite::memory:", "sqlite://:memory:", &by_mode] {
        let _pool = db::connect_sqlite(memory).await.unwrap();
    }

    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    assert!(!Path::new(":memory:").exists());
}

#[tokio::test]
async fn a_path_that_only_looks_like_memory_is_made_private() {
    let dir = tempfile::tempdir().unwrap();

    for name in ["mode=memory.db", ":memory:.db", "cache::memory:"] {
        let path = dir.path().join(name);

        let _pool = db::connect_sqlite(&url(&path)).await.unwrap();

        assert_eq!(mode(&path), 0o600, "{name}");
    }
}

#[tokio::test]
async fn a_uri_file_name_is_refused_as_its_file_could_not_be_protected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory.db");

    let refused = db::connect_sqlite(&format!("sqlite://file:{}", path.display())).await;

    assert_invalid_input(refused);
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
}

#[tokio::test]
async fn a_directory_is_refused_and_keeps_its_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inventory");
    fs::create_dir(&path).unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();

    for refused in [
        db::connect_sqlite(&url(&path)).await,
        db::connect_existing_sqlite(&url(&path)).await,
    ] {
        assert_invalid_input(refused);
    }

    assert_eq!(mode(&path), 0o755);
}
