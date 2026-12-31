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
        Ok(self.store_first_password(password).await?.is_some())
    }

    /// As [`Service::set_first_password`], returning the hash it stored.
    pub(crate) async fn store_first_password(
        &self,
        password: &str,
    ) -> ServiceResult<Option<String>> {
        let hash = hash(password).await?;
        let inserted = sqlx::query(
            "INSERT INTO users (id, name, name_key, password_hash) \
             VALUES (1, 'admin', 'admin', ?) ON CONFLICT DO NOTHING",
        )
        .bind(&hash)
        .execute(&self.pool)
        .await?;
        let stored = inserted.rows_affected() == 1;
        if stored {
            tracing::info!("the first password is set");
        }
        Ok(stored.then_some(hash))
    }

    /// Whether `password` is the admin password; `false` while none is set.
    pub async fn check_password(&self, password: &str) -> ServiceResult<bool> {
        Ok(self.verified_password_hash(password).await?.is_some())
    }

    /// The stored hash, if `password` is the one it was made from.
    pub(crate) async fn verified_password_hash(
        &self,
        password: &str,
    ) -> ServiceResult<Option<String>> {
        let Some(hash) = stored_hash(&self.pool).await? else {
            return Ok(None);
        };
        let password = password.to_owned();
        let (verified, hash) = tokio::task::spawn_blocking(move || {
            (password_auth::verify_password(password, &hash), hash)
        })
        .await
        .map_err(std::io::Error::from)?;
        match verified {
            Ok(()) => Ok(Some(hash)),
            Err(VerifyError::PasswordInvalid) => Ok(None),
            Err(error) => Err(sqlx::Error::Decode(Box::new(error)).into()),
        }
    }
}

/// Replaces the admin password, turns codes off, removes every passkey and ends every session.
/// Returns the names of the API keys, which stay valid.
pub async fn reset_password(pool: &SqlitePool, password: &str) -> ServiceResult<Vec<String>> {
    let hash = hash(password).await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO users (id, name, name_key, password_hash) VALUES (1, 'admin', 'admin', ?) \
         ON CONFLICT (id) DO UPDATE SET password_hash = excluded.password_hash",
    )
    .bind(hash)
    .execute(&mut *tx)
    .await?;
    for sql in [
        "DELETE FROM sessions",
        "DELETE FROM codes",
        "DELETE FROM recovery_codes",
        "DELETE FROM passkeys",
    ] {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    let keys = sqlx::query_scalar("SELECT name FROM api_keys ORDER BY name")
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(keys)
}

async fn stored_hash(pool: &SqlitePool) -> ServiceResult<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT password_hash FROM users WHERE password_hash IS NOT NULL")
            .fetch_optional(pool)
            .await?,
    )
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
