//! The operations on the inventory, shared by every front end.

/// The SQL condition on `users` for a person who can sign in: has a password and is not removed.
macro_rules! can_sign_in {
    () => {
        "users.password_hash IS NOT NULL AND users.removed_at IS NULL"
    };
}

mod admin;
mod api_keys;
mod attachments;
mod codes;
mod comments;
mod details;
mod export;
mod export_csv;
mod fields;
mod homebox;
mod item_filter;
mod items;
mod locations;
mod passkeys;
mod people;
mod restore;
#[cfg(test)]
mod revocation_tests;
mod search;
mod sessions;
mod tags;
mod unpack;

use std::fmt;
use std::path::PathBuf;

use prince_inventory_core::{ArchiveError, EntityType, FieldKey, LocationId, ValidationError};
use sqlx::sqlite::{Sqlite, SqliteConnection, SqlitePool};
use sqlx::{Error as SqlxError, Transaction};
use thiserror::Error;

use crate::blob::BlobStore;
use crate::thumbnails::ThumbnailCache;

pub use crate::thumbnails::Thumbnail;
pub(crate) use admin::FIRST_PERSON;
pub use admin::{PasswordReset, person_to_reset, reset_password};
pub(crate) use codes::{Outcome, Refusal, code_secret, new_secret, step_of};
pub(crate) use details::{ItemDetails, LocationDetails};
pub use export::Export;
pub use people::remove_person_named;
pub use restore::IncomingArchive;
pub(crate) use sessions::Credential;

/// The kind of record an error is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entity {
    Item,
    Location,
    Tag,
    Attachment,
    Comment,
    ApiKey,
    Passkey,
    Person,
}

impl fmt::Display for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Item => "item",
            Self::Location => "location",
            Self::Tag => "tag",
            Self::Attachment => "attachment",
            Self::Comment => "comment",
            Self::ApiKey => "API key",
            Self::Passkey => "passkey",
            Self::Person => "person",
        })
    }
}

/// Why a service operation did not happen.
#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("{entity} {id} does not exist")]
    NotFound { entity: Entity, id: i64 },
    /// No record has the label code asked for, or it is no code at all.
    #[error("no item has this code")]
    CodeNotFound,
    #[error("there is no {} field '{}'", entity.as_str(), key.as_str())]
    FieldNotFound { entity: EntityType, key: FieldKey },
    #[error(
        "{count} {} records hold a value of field '{}' that the new definition does not allow",
        entity.as_str(),
        key.as_str()
    )]
    IncompatibleValues {
        entity: EntityType,
        key: FieldKey,
        count: u64,
    },
    #[error(
        "{count} {} records have a value for field '{}'; the field can only be deleted by discarding them",
        entity.as_str(),
        key.as_str()
    )]
    FieldHasValues {
        entity: EntityType,
        key: FieldKey,
        count: u64,
    },
    #[error(transparent)]
    Validation(#[from] ValidationError),
    /// A stored record or file cannot be exported: no restore would take it, it cannot be read,
    /// or the export would pass its size limit.
    #[error(transparent)]
    DamagedData(#[from] ArchiveError),
    /// An archive to restore that cannot be read, or has something it should not have.
    #[error(transparent)]
    InvalidArchive(ArchiveError),
    /// A Homebox file that cannot be read, or has rows that do not fit, which this names.
    #[error("{0}")]
    InvalidHomeboxFile(String),
    #[error("an archive can have at most {0} bytes, as sent and as unpacked")]
    ArchiveTooLarge(u64),
    #[error(
        "the inventory is not empty: an archive is restored only into one without items, \
         locations, tags, custom fields, attachments and comments"
    )]
    InventoryNotEmpty,
    #[error("the session or API key of the request has ended")]
    CallerGone,
    #[error("{0}")]
    Conflict(String),
    #[error("location {} is, or lies inside, location {}: that would create a cycle", parent.0, location.0)]
    Cycle {
        location: LocationId,
        parent: LocationId,
    },
    #[error("location is not empty: {items} items, {children} child locations")]
    NotEmpty { items: i64, children: i64 },
    #[error("cannot adjust quantity {available} by {delta}: not enough in stock")]
    InsufficientQuantity { available: i64, delta: i64 },
    #[error("cannot adjust quantity {available} by {delta}: the result is too large")]
    QuantityOverflow { available: i64, delta: i64 },
    #[error("attachment is not a supported image")]
    NotAnImage,
    #[error("too many thumbnails are being generated; try again shortly")]
    ThumbnailsBusy,
    #[error("the attachments directory {} is in use by another process", .0.display())]
    DirectoryInUse(PathBuf),
    #[error("cannot open the attachments directory {}: {source}", dir.display())]
    AttachmentsDirectory {
        dir: PathBuf,
        source: std::io::Error,
    },
    #[error("database operation failed")]
    Database(#[from] SqlxError),
    #[error("attachment storage failed")]
    Storage(#[from] std::io::Error),
    #[error("the system gave no random numbers")]
    Random(#[from] getrandom::Error),
}

impl ServiceError {
    fn not_found(entity: Entity, id: i64) -> Self {
        Self::NotFound { entity, id }
    }
}

pub type ServiceResult<T> = Result<T, ServiceError>;

/// Inventory operations on a migrated database and a directory of attachment files.
///
/// A service and its clones hold the directory alone, until the last of them is dropped.
#[derive(Debug, Clone)]
pub struct Service {
    pool: SqlitePool,
    blobs: BlobStore,
    thumbnails: ThumbnailCache,
}

impl Service {
    /// Creates the attachment directory if it is missing, and fails with
    /// [`ServiceError::DirectoryInUse`] while another process or service holds it.
    pub fn open(pool: SqlitePool, attachments_dir: impl Into<PathBuf>) -> ServiceResult<Self> {
        let dir = attachments_dir.into();
        match BlobStore::open(dir.clone()) {
            Ok(Some(blobs)) => Ok(Self {
                pool,
                blobs,
                thumbnails: ThumbnailCache::new(),
            }),
            Ok(None) => Err(ServiceError::DirectoryInUse(dir)),
            Err(source) => Err(ServiceError::AttachmentsDirectory { dir, source }),
        }
    }

    /// Fails unless the database answers.
    pub async fn check_database(&self) -> ServiceResult<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Takes the write lock up front, so nothing read in the transaction can change before it commits.
    async fn begin_write(&self) -> ServiceResult<Transaction<'static, Sqlite>> {
        Ok(self.pool.begin_with("BEGIN IMMEDIATE").await?)
    }
}

async fn require(conn: &mut SqliteConnection, entity: Entity, id: i64) -> ServiceResult<()> {
    let sql = match entity {
        Entity::Item => "SELECT 1 FROM items WHERE id = ?",
        Entity::Location => "SELECT 1 FROM locations WHERE id = ?",
        Entity::Tag => "SELECT 1 FROM tags WHERE id = ?",
        Entity::Attachment => "SELECT 1 FROM attachments WHERE id = ?",
        Entity::Comment => "SELECT 1 FROM comments WHERE id = ?",
        Entity::ApiKey => "SELECT 1 FROM api_keys WHERE id = ?",
        Entity::Passkey => "SELECT 1 FROM passkeys WHERE id = ?",
        Entity::Person => "SELECT 1 FROM users WHERE id = ?",
    };
    match sqlx::query(sql).bind(id).fetch_optional(conn).await? {
        Some(_) => Ok(()),
        None => Err(ServiceError::not_found(entity, id)),
    }
}
