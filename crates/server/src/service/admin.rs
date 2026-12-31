use std::sync::LazyLock;

use password_auth::VerifyError;
use prince_inventory_core::{PersonId, validate_name, validate_password};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnection, SqliteExecutor};

use super::people::person_named;
use super::{Service, ServiceError, ServiceResult};

/// The person that first-run setup makes.
pub(crate) const FIRST_PERSON: PersonId = PersonId(1);

/// Checked against where there is no hash, so that such a miss takes as long as a wrong password.
static NO_ONES_HASH: LazyLock<String> =
    LazyLock::new(|| password_auth::generate_hash("no one's password"));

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

    /// Whether signing in with a password takes a name: two or more people can sign in.
    pub(crate) async fn name_needed(&self) -> ServiceResult<bool> {
        let sql = concat!("SELECT COUNT(*) > 1 FROM users WHERE ", can_sign_in!());
        Ok(sqlx::query_scalar(sql).fetch_one(&self.pool).await?)
    }

    /// Who `password` signs in, with the stored hash it matched: the only person who can sign in,
    /// or, where there are more, the one named `name`, ignoring case. Every miss takes as long as
    /// a wrong password.
    pub(crate) async fn verify_sign_in(
        &self,
        name: Option<&str>,
        password: &str,
    ) -> ServiceResult<Option<(PersonId, String)>> {
        let sql = concat!(
            "SELECT id, password_hash FROM users WHERE ",
            can_sign_in!(),
            " AND (name_key = ? OR (SELECT COUNT(*) FROM users WHERE ",
            can_sign_in!(),
            ") = 1)"
        );
        let found: Option<(i64, String)> = sqlx::query_as(sql)
            .bind(name.map(|name| name.trim().to_lowercase()))
            .fetch_optional(&self.pool)
            .await?;
        let (person, hash) = found.unzip();
        let matched = verify(password, hash).await?;
        Ok(person.map(PersonId).zip(matched))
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
        verify(password, hash).await
    }
}

/// `hash`, if `password` is the one it was made from. Without a hash nothing matches, after the
/// same work.
async fn verify(password: &str, hash: Option<String>) -> ServiceResult<Option<String>> {
    let password = password.to_owned();
    let (verified, hash) = tokio::task::spawn_blocking(move || {
        // Made ahead of either kind of check, or the first miss alone would wait for it.
        let no_ones = LazyLock::force(&NO_ONES_HASH);
        let checked = hash.as_deref().unwrap_or(no_ones);
        (password_auth::verify_password(password, checked), hash)
    })
    .await
    .map_err(std::io::Error::from)?;
    match verified {
        Ok(()) => Ok(hash),
        Err(VerifyError::PasswordInvalid) => Ok(None),
        Err(error) => Err(sqlx::Error::Decode(Box::new(error)).into()),
    }
}

/// What [`reset_password`] leaves, for the command to report.
#[derive(Debug)]
pub struct PasswordReset {
    /// The name of the person whose password it is.
    pub person: String,
    /// The names of the API keys that are theirs or nobody's, which stay valid.
    pub api_keys: Vec<String>,
    /// Everyone who is not removed, by name, each marked `(joined)` or `(not joined)`.
    pub people: Vec<String>,
}

/// The name of the person [`reset_password`] would be for, or `None` while there is nobody, when
/// it would make `admin`. Fails as it does.
pub async fn person_to_reset(
    pool: &SqlitePool,
    name: Option<&str>,
) -> ServiceResult<Option<String>> {
    let mut conn = pool.acquire().await?;
    let target = reset_target(&mut conn, name).await?;
    Ok(target.map(|(_, name)| name))
}

/// Sets the password of the person named `name`, ignoring case, turns their codes off, removes
/// their passkeys, brings them back if they were removed and ends every session and join link.
/// The name may be left out while only one person can sign in. With no person yet, makes one named
/// `admin`.
pub async fn reset_password(
    pool: &SqlitePool,
    name: Option<&str>,
    password: &str,
) -> ServiceResult<PasswordReset> {
    let hash = hash(password).await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let (person, name) = match reset_target(&mut tx, name).await? {
        Some((person, name)) => {
            sqlx::query("UPDATE users SET password_hash = ?, removed_at = NULL WHERE id = ?")
                .bind(hash)
                .bind(person.0)
                .execute(&mut *tx)
                .await?;
            (person, name)
        }
        None => {
            sqlx::query(
                "INSERT INTO users (id, name, name_key, password_hash) \
                 VALUES (?, 'admin', 'admin', ?)",
            )
            .bind(FIRST_PERSON.0)
            .bind(hash)
            .execute(&mut *tx)
            .await?;
            (FIRST_PERSON, "admin".to_owned())
        }
    };
    for sql in ["DELETE FROM sessions", "DELETE FROM join_links"] {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    for sql in [
        "DELETE FROM codes WHERE user_id = ?",
        "DELETE FROM recovery_codes WHERE user_id = ?",
        "DELETE FROM passkeys WHERE user_id = ?",
    ] {
        sqlx::query(sql).bind(person.0).execute(&mut *tx).await?;
    }
    let api_keys = sqlx::query_scalar(
        "SELECT name FROM api_keys WHERE user_id = ? OR user_id IS NULL ORDER BY name",
    )
    .bind(person.0)
    .fetch_all(&mut *tx)
    .await?;
    let people = sqlx::query_scalar(
        "SELECT name || IIF(password_hash IS NULL, ' (not joined)', ' (joined)') \
         FROM users WHERE removed_at IS NULL ORDER BY name_key",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(PasswordReset {
        person: name,
        api_keys,
        people,
    })
}

/// Who a password reset is for; `None` while there is nobody at all.
async fn reset_target(
    conn: &mut SqliteConnection,
    name: Option<&str>,
) -> ServiceResult<Option<(PersonId, String)>> {
    if let Some(name) = name {
        return person_named(conn, name).await.map(Some);
    }
    let sql = concat!("SELECT id, name FROM users WHERE ", can_sign_in!());
    let mut able: Vec<(i64, String)> = sqlx::query_as(sql).fetch_all(&mut *conn).await?;
    if able.len() == 1 {
        return Ok(able.pop().map(|(id, name)| (PersonId(id), name)));
    }
    let names: Vec<String> =
        sqlx::query_scalar("SELECT name FROM users WHERE removed_at IS NULL ORDER BY name_key")
            .fetch_all(conn)
            .await?;
    if names.is_empty() {
        return Ok(None);
    }
    Err(ServiceError::Conflict(format!(
        "name the person whose password to reset, one of: {}",
        names.join(", ")
    )))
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

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::db;
    use crate::service::Service;

    // Compares wall-clock times: a password check is many times slower than the lookup alone, so
    // half of it still tells them apart on a busy machine.
    #[tokio::test]
    async fn a_name_nobody_has_takes_a_password_check_too() {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        service
            .set_first_person("Ann", "the password")
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO users (name, name_key, password_hash) \
             SELECT 'Bo', 'bo', password_hash FROM users",
        )
        .execute(&pool)
        .await
        .unwrap();
        let fastest = async |name: &str| {
            let mut fastest = Duration::MAX;
            for _ in 0..3 {
                let started = Instant::now();
                let found = service.verify_sign_in(Some(name), "a wrong one").await;
                assert_eq!(found.unwrap(), None);
                fastest = fastest.min(started.elapsed());
            }
            fastest
        };

        let wrong_password = fastest("Ann").await;
        let unknown_name = fastest("nobody").await;

        assert!(
            unknown_name > wrong_password / 2,
            "{unknown_name:?} {wrong_password:?}"
        );
    }
}
