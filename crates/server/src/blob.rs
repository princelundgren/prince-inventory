use std::fs::{DirBuilder, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prince_inventory_core::Sha256Digest;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::sync::{Mutex, OwnedMutexGuard};

const LOCK_FILE: &str = ".lock";
const TEMP_PREFIX: &str = ".upload-";
const TEMP_SUFFIX: &str = ".tmp";

/// Files named by their digest, flat under one directory that this store and its clones hold alone.
#[derive(Debug, Clone)]
pub(crate) struct BlobStore {
    root: PathBuf,
    lock: Arc<Mutex<()>>,
    /// Locked until the last clone is dropped.
    _held: Arc<File>,
}

impl BlobStore {
    /// Creates the directory if it is missing; `Ok(None)` if another process or store holds it.
    pub(crate) fn open(root: PathBuf) -> io::Result<Option<Self>> {
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&root)?;
        let mut options = File::options();
        options.create(true).truncate(false).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let held = options.open(root.join(LOCK_FILE))?;
        match held.try_lock() {
            Ok(()) => Ok(Some(Self {
                root,
                lock: Arc::default(),
                _held: Arc::new(held),
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(err)) => Err(err),
        }
    }

    /// Hold this from placing or releasing a blob until the rows naming it are committed.
    pub(crate) async fn lock(&self) -> OwnedMutexGuard<()> {
        self.lock.clone().lock_owned().await
    }

    /// A new temporary file in the directory, under a name the sweep removes if dropping it did
    /// not.
    pub(crate) fn temp_file(&self) -> io::Result<NamedTempFile> {
        temp_file_in(&self.root)
    }

    pub(crate) async fn exists(&self, digest: &Sha256Digest) -> io::Result<bool> {
        let path = self.path(digest);
        blocking(move || path.try_exists()).await
    }

    pub(crate) async fn put(&self, digest: &Sha256Digest, bytes: Vec<u8>) -> io::Result<()> {
        let (root, path) = (self.root.clone(), self.path(digest));
        blocking(move || write_atomically(&root, &path, &bytes)).await
    }

    pub(crate) async fn open_blob(&self, digest: &Sha256Digest) -> io::Result<tokio::fs::File> {
        tokio::fs::File::open(self.path(digest)).await
    }

    /// Succeeds if the blob is already gone.
    pub(crate) async fn remove(&self, digest: &Sha256Digest) -> io::Result<()> {
        self.remove_path(self.path(digest)).await
    }

    /// Succeeds if the file is already gone.
    pub(crate) async fn remove_path(&self, path: PathBuf) -> io::Result<()> {
        blocking(move || match std::fs::remove_file(path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        })
        .await
    }

    /// The blobs in the directory, and the temporary files an interrupted write left in it. Other
    /// files are in neither.
    pub(crate) async fn scan(&self) -> io::Result<(Vec<Sha256Digest>, Vec<PathBuf>)> {
        let root = self.root.clone();
        blocking(move || {
            let (mut blobs, mut leftovers) = (Vec::new(), Vec::new());
            for entry in std::fs::read_dir(root)? {
                let entry = entry?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if !entry.file_type()?.is_file() {
                    continue;
                }
                if let Ok(digest) = Sha256Digest::parse(&name) {
                    blobs.push(digest);
                } else if name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX) {
                    leftovers.push(entry.path());
                }
            }
            Ok((blobs, leftovers))
        })
        .await
    }

    fn path(&self, digest: &Sha256Digest) -> PathBuf {
        self.root.join(digest.as_str())
    }
}

/// Hands the bytes back with their digest, since hashing moves them to another thread.
pub(crate) async fn with_digest(bytes: Vec<u8>) -> io::Result<(Sha256Digest, Vec<u8>)> {
    blocking(move || {
        let hex: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let digest = Sha256Digest::parse(&hex).expect("SHA-256 in lowercase hex is a valid digest");
        Ok((digest, bytes))
    })
    .await
}

fn temp_file_in(root: &Path) -> io::Result<NamedTempFile> {
    tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .suffix(TEMP_SUFFIX)
        .tempfile_in(root)
}

fn write_atomically(root: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    if !path.try_exists()? {
        let mut file = temp_file_in(root)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
    }
    // The rename must reach disk before a row naming the blob is committed.
    #[cfg(unix)]
    std::fs::File::open(root)?.sync_all()?;
    Ok(())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work).await?
}
