use password_auth::VerifyError;
use prince_inventory_core::{PersonId, validate_name, validate_password};
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteExecutor;

use super::{Service, ServiceResult};

/// The person that first-run setup makes, and the one [`reset_password`] is for.
pub(crate) const FIRST_PERSON: PersonId = PersonId(1);

impl Service {
    pub async fn has_password(&self) -> ServiceResult<bool> {
        let has = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE password_hash IS NOT NULL)",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(has)
    }

    /// Makes the first person, unless there is one already, and says whether it did.
    pub async fn set_first_person(&self, name: &str, password: &str) -> ServiceResult<bool> {
        Ok(self.store_first_person(name, password).await?.is_some())
    }

    /// [`Service::set_first_person`] with the name `admin`.
    pub async fn set_first_password(&self, password: &str) -> ServiceResult<bool> {
        self.set_first_person("admin", password).await
    }

    /// As [`Service::set_first_person`], returning the hash it stored.
    pub(crate) async fn store_first_person(
        &self,
        name: &str,
        password: &str,
    ) -> ServiceResult<Option<String>> {
        let name = validate_name(name)?;
        let hash = hash(password).await?;
        let inserted = sqlx::query(
            "INSERT INTO users (id, name, name_key, password_hash) \
             VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(FIRST_PERSON.0)
        .bind(&name)
        .bind(name.to_lowercase())
        .bind(&hash)
        .execute(&self.pool)
        .await?;
        let stored = inserted.rows_affected() == 1;
        if stored {
            tracing::info!("the first password is set");
        }
        Ok(stored.then_some(hash))
    }

    /// Whether `password` is that of the person with the lowest ID who can sign in; `false` while
    /// nobody can.
    pub async fn check_password(&self, password: &str) -> ServiceResult<bool> {
        let Some(person) = first_person(&self.pool).await? else {
            return Ok(false);
        };
        let hash = self.verified_password_hash(person, password).await?;
        Ok(hash.is_some())
    }

    /// The person with the lowest ID who can sign in.
    pub(crate) async fn first_person(&self) -> ServiceResult<Option<PersonId>> {
        first_person(&self.pool).await
    }

    /// The stored hash of `person`, if `password` is the one it was made from and they can sign
    /// in.
    pub(crate) async fn verified_password_hash(
        &self,
        person: PersonId,
        password: &str,
    ) -> ServiceResult<Option<String>> {
        let sql = concat!(
            "SELECT password_hash FROM users WHERE id = ? AND ",
            can_sign_in!()
        );
        let hash: Option<String> = sqlx::query_scalar(sql)
            .bind(person.0)
            .fetch_optional(&self.pool)
            .await?;
        let Some(hash) = hash else {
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

/// Replaces the first person's password, turns their codes off, removes their passkeys and ends
/// every session. With no person yet, makes one named `admin`. Returns the names of the API
/// keys, which stay valid.
pub async fn reset_password(pool: &SqlitePool, password: &str) -> ServiceResult<Vec<String>> {
    let hash = hash(password).await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "INSERT INTO users (id, name, name_key, password_hash) VALUES (?, 'admin', 'admin', ?) \
         ON CONFLICT (id) DO UPDATE SET password_hash = excluded.password_hash",
    )
    .bind(FIRST_PERSON.0)
    .bind(hash)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM sessions")
        .execute(&mut *tx)
        .await?;
    for sql in [
        "DELETE FROM codes WHERE user_id = ?",
        "DELETE FROM recovery_codes WHERE user_id = ?",
        "DELETE FROM passkeys WHERE user_id = ?",
    ] {
        sqlx::query(sql)
            .bind(FIRST_PERSON.0)
            .execute(&mut *tx)
            .await?;
    }
    let keys = sqlx::query_scalar("SELECT name FROM api_keys ORDER BY name")
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(keys)
}

/// The person with the lowest ID who can sign in.
pub(super) async fn first_person(
    executor: impl SqliteExecutor<'_>,
) -> ServiceResult<Option<PersonId>> {
    let sql = concat!(
        "SELECT id FROM users WHERE ",
        can_sign_in!(),
        " ORDER BY id LIMIT 1"
    );
    let id: Option<i64> = sqlx::query_scalar(sql).fetch_optional(executor).await?;
    Ok(id.map(PersonId))
}

/// The Argon2id hash of a password of an accepted length, worked out off the async threads.
pub(super) async fn hash(password: &str) -> ServiceResult<String> {
    validate_password(password)?;
    let password = password.to_owned();
    let hash = tokio::task::spawn_blocking(move || password_auth::generate_hash(password))
        .await
        .map_err(std::io::Error::from)?;
    Ok(hash)
}
