use std::fs::{DirBuilder, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use prince_inventory_core::Sha256Digest;
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempPath};
use tokio::sync::{Mutex, OwnedMutexGuard};

const LOCK_FILE: &str = ".lock";
const TEMP_PREFIX: &str = ".upload-";
pub(crate) const TEMP_SUFFIX: &str = ".tmp";
const THUMBNAILS_DIR: &str = ".thumbnails";
/// Part of the cache path and the `ETag`. Raise it when a change alters the thumbnails made, or
/// which images get one, since `.orig` markers are kept as well.
pub(crate) const THUMBNAILS_VERSION: &str = "v1";
pub(crate) const THUMB_TEMP_PREFIX: &str = ".thumb-";

/// Files named by their digest, flat under one directory that this store and its clones hold alone.
/// Thumbnails made from them are cached in `.thumbnails` below it.
#[derive(Debug, Clone)]
pub(crate) struct BlobStore {
    root: PathBuf,
    lock: Arc<Mutex<()>>,
    /// How many are reading files that must stay; changed only under the lock.
    keeping: Arc<AtomicUsize>,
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
                keeping: Arc::default(),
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

    /// Keeps unused files from being removed until [`stop_keeping`](Self::stop_keeping). The
    /// caller holds the lock.
    pub(crate) fn keep_files(&self) {
        self.keeping.fetch_add(1, Ordering::SeqCst);
    }

    /// Ends one [`keep_files`](Self::keep_files), and says whether none is left. The caller holds
    /// the lock.
    pub(crate) fn stop_keeping(&self) -> bool {
        self.keeping.fetch_sub(1, Ordering::SeqCst) == 1
    }

    pub(crate) fn keeps_files(&self) -> bool {
        self.keeping.load(Ordering::SeqCst) > 0
    }

    pub(crate) async fn exists(&self, digest: &Sha256Digest) -> io::Result<bool> {
        let path = self.path(digest);
        blocking(move || path.try_exists()).await
    }

    pub(crate) async fn put(&self, digest: &Sha256Digest, bytes: Vec<u8>) -> io::Result<()> {
        let (root, path, digest) = (self.root.clone(), self.path(digest), digest.clone());
        blocking(move || {
            write_atomically(&root, &path, &bytes)?;
            // A re-upload may repair a damaged blob, so drop any cached thumbnails for it.
            remove_thumbnails_sync(&root, &digest);
            Ok(())
        })
        .await
    }

    /// Those of the digests that have no file here.
    pub(crate) async fn missing(
        &self,
        digests: Vec<Sha256Digest>,
    ) -> io::Result<Vec<Sha256Digest>> {
        let store = self.clone();
        blocking(move || {
            let mut missing = Vec::new();
            for digest in digests {
                if !store.path(&digest).try_exists()? {
                    missing.push(digest);
                }
            }
            Ok(missing)
        })
        .await
    }

    /// Gives temporary files of this directory, whose content has reached the disk, the name of
    /// their digest. A file that has the name already is replaced.
    pub(crate) async fn place(&self, files: Vec<(Sha256Digest, TempPath)>) -> io::Result<()> {
        let store = self.clone();
        blocking(move || {
            for (digest, file) in files {
                file.persist(store.path(&digest))?;
                remove_thumbnails_sync(&store.root, &digest);
            }
            sync_directory(&store.root)
        })
        .await
    }

    pub(crate) async fn open_blob(&self, digest: &Sha256Digest) -> io::Result<tokio::fs::File> {
        tokio::fs::File::open(self.path(digest)).await
    }

    /// Succeeds if the blob is already gone. Also removes any cached thumbnails for the digest.
    pub(crate) async fn remove(&self, digest: &Sha256Digest) -> io::Result<()> {
        let (root, path, digest) = (self.root.clone(), self.path(digest), digest.clone());
        blocking(move || {
            match std::fs::remove_file(path) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
                _ => {}
            }
            remove_thumbnails_sync(&root, &digest);
            Ok(())
        })
        .await
    }

    /// Succeeds if the file is already gone.
    pub(crate) async fn remove_path(&self, path: PathBuf) -> io::Result<()> {
        blocking(move || match std::fs::remove_file(path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        })
        .await
    }

    /// The blobs in the directory, and the temporary files an interrupted write left in it or
    /// under `.thumbnails`. Other files are in neither.
    pub(crate) async fn scan(&self) -> io::Result<(Vec<Sha256Digest>, Vec<PathBuf>)> {
        let root = self.root.clone();
        blocking(move || {
            let (mut blobs, mut leftovers) = (Vec::new(), Vec::new());
            for entry in std::fs::read_dir(&root)? {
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
            leftovers.extend(thumbnail_leftovers(&root));
            Ok((blobs, leftovers))
        })
        .await
    }

    pub(crate) fn path(&self, digest: &Sha256Digest) -> PathBuf {
        self.root.join(digest.as_str())
    }

    pub(crate) fn thumbnail_dir(&self, digest: &Sha256Digest) -> PathBuf {
        self.root
            .join(THUMBNAILS_DIR)
            .join(THUMBNAILS_VERSION)
            .join(digest.as_str())
    }
}

fn subdirectories(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
}

fn thumbnail_leftovers(root: &Path) -> Vec<PathBuf> {
    let mut leftovers = Vec::new();
    for version in subdirectories(&root.join(THUMBNAILS_DIR)) {
        for dir in subdirectories(&version) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if entry.file_type().is_ok_and(|kind| kind.is_file())
                    && name.starts_with(THUMB_TEMP_PREFIX)
                    && name.ends_with(TEMP_SUFFIX)
                {
                    leftovers.push(entry.path());
                }
            }
        }
    }
    leftovers
}

fn remove_thumbnails_sync(root: &Path, digest: &Sha256Digest) {
    let thumbs_root = root.join(THUMBNAILS_DIR);
    let versions = match std::fs::read_dir(&thumbs_root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            tracing::warn!(%error, sha256 = digest.as_str(), "failed to read thumbnails directory");
            return;
        }
    };
    for version in versions.flatten() {
        let dir = version.path().join(digest.as_str());
        if let Err(error) = std::fs::remove_dir_all(&dir)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, sha256 = digest.as_str(), "failed to remove cached thumbnails");
        }
    }
}

/// Hands the bytes back with their digest, since hashing moves them to another thread.
pub(crate) async fn with_digest(bytes: Vec<u8>) -> io::Result<(Sha256Digest, Vec<u8>)> {
    blocking(move || Ok((digest_of(Sha256::new_with_prefix(&bytes)), bytes))).await
}

pub(crate) fn digest_of(hash: Sha256) -> Sha256Digest {
    let hex: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Sha256Digest::parse(&hex).expect("SHA-256 in lowercase hex is a valid digest")
}

fn temp_file_in(root: &Path) -> io::Result<NamedTempFile> {
    tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .suffix(TEMP_SUFFIX)
        .tempfile_in(root)
}

fn write_atomically(root: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = temp_file_in(root)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    sync_directory(root)
}

/// A rename must reach disk before a row naming the blob is committed.
fn sync_directory(root: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(root)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = root;
    Ok(())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work).await?
}
