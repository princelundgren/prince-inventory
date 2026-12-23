use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prince_inventory_core::Sha256Digest;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::sync::{Mutex, OwnedMutexGuard};

/// Files named by their digest, flat under one directory.
#[derive(Debug, Clone)]
pub(crate) struct BlobStore {
    root: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl BlobStore {
    pub(crate) fn open(root: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&root)?;
        Ok(Self {
            root,
            lock: Arc::default(),
        })
    }

    /// Hold this from placing or releasing a blob until the rows naming it are committed.
    pub(crate) async fn lock(&self) -> OwnedMutexGuard<()> {
        self.lock.clone().lock_owned().await
    }

    pub(crate) async fn put(&self, digest: &Sha256Digest, bytes: Vec<u8>) -> io::Result<()> {
        let (root, path) = (self.root.clone(), self.path(digest));
        blocking(move || write_atomically(&root, &path, &bytes)).await
    }

    pub(crate) async fn read(&self, digest: &Sha256Digest) -> io::Result<Vec<u8>> {
        let path = self.path(digest);
        blocking(move || std::fs::read(path)).await
    }

    /// Succeeds if the blob is already gone.
    pub(crate) async fn remove(&self, digest: &Sha256Digest) -> io::Result<()> {
        let path = self.path(digest);
        blocking(move || match std::fs::remove_file(path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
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

fn write_atomically(root: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    if !path.try_exists()? {
        let mut file = NamedTempFile::new_in(root)?;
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
