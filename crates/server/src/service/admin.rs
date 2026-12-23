use password_auth::VerifyError;
use prince_inventory_core::validate_password;
use sqlx::SqlitePool;

use super::{Service, ServiceResult};

impl Service {
    pub async fn has_password(&self) -> ServiceResult<bool> {
        Ok(stored_hash(&self.pool).await?.is_some())
    }

    /// Sets the password unless one is set already, and says whether it did.
    pub async fn set_first_password(&self, password: &str) -> ServiceResult<bool> {
        let hash = hash(password).await?;
        let inserted = sqlx::query(
            "INSERT INTO admin (id, password_hash) VALUES (1, ?) ON CONFLICT DO NOTHING",
        )
        .bind(hash)
        .execute(&self.pool)
        .await?;
        Ok(inserted.rows_affected() == 1)
    }

    /// Whether `password` is the admin password; `false` while none is set.
    pub async fn check_password(&self, password: &str) -> ServiceResult<bool> {
        let Some(hash) = stored_hash(&self.pool).await? else {
            return Ok(false);
        };
        let password = password.to_owned();
        let verified =
            tokio::task::spawn_blocking(move || password_auth::verify_password(password, &hash))
                .await
                .map_err(std::io::Error::from)?;
        match verified {
            Ok(()) => Ok(true),
            Err(VerifyError::PasswordInvalid) => Ok(false),
            Err(error) => Err(sqlx::Error::Decode(Box::new(error)).into()),
        }
    }
}

/// Replaces the admin password and ends every session. Returns the names of the API keys, which
/// stay valid.
pub async fn reset_password(pool: &SqlitePool, password: &str) -> ServiceResult<Vec<String>> {
    let hash = hash(password).await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO admin (id, password_hash) VALUES (1, ?) \
         ON CONFLICT (id) DO UPDATE SET password_hash = excluded.password_hash",
    )
    .bind(hash)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM sessions")
        .execute(&mut *tx)
        .await?;
    let keys = sqlx::query_scalar("SELECT name FROM api_keys ORDER BY name")
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(keys)
}

async fn stored_hash(pool: &SqlitePool) -> ServiceResult<Option<String>> {
    Ok(sqlx::query_scalar("SELECT password_hash FROM admin")
        .fetch_optional(pool)
        .await?)
}

/// The Argon2id hash of a password of an accepted length, worked out off the async threads.
async fn hash(password: &str) -> ServiceResult<String> {
    validate_password(password)?;
    let password = password.to_owned();
    let hash = tokio::task::spawn_blocking(move || password_auth::generate_hash(password))
        .await
        .map_err(std::io::Error::from)?;
    Ok(hash)
}
