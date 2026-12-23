//! The operations on the inventory, shared by every front end.

mod items;
mod locations;
mod search;
mod tags;

use std::fmt;

use prince_inventory_core::{LocationId, ValidationError};
use sqlx::sqlite::{Sqlite, SqliteConnection, SqlitePool};
use sqlx::{Error as SqlxError, Transaction};
use thiserror::Error;

/// The kind of record an error is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entity {
    Item,
    Location,
    Tag,
}

impl fmt::Display for Entity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Item => "item",
            Self::Location => "location",
            Self::Tag => "tag",
        })
    }
}

/// Why a service operation did not happen.
#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("{entity} {id} does not exist")]
    NotFound { entity: Entity, id: i64 },
    #[error(transparent)]
    Validation(#[from] ValidationError),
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
    #[error("database operation failed")]
    Database(#[from] SqlxError),
}

impl ServiceError {
    fn not_found(entity: Entity, id: i64) -> Self {
        Self::NotFound { entity, id }
    }
}

pub type ServiceResult<T> = Result<T, ServiceError>;

/// Inventory operations on a migrated database.
#[derive(Debug, Clone)]
pub struct Service {
    pool: SqlitePool,
}

impl Service {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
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
    };
    match sqlx::query(sql).bind(id).fetch_optional(conn).await? {
        Some(_) => Ok(()),
        None => Err(ServiceError::not_found(entity, id)),
    }
}
