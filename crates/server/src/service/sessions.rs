use sqlx::sqlite::SqliteConnection;

use super::codes::{Purpose, now, use_code};
use super::{Outcome, Refusal, Service, ServiceResult};
use crate::token::{digest, new_token};

/// The token a request came with.
#[derive(Clone)]
pub(crate) enum Credential {
    Session(String),
    ApiKey(String),
}

impl Credential {
    /// Whether the session or key it was let in with is still there. A key never changes scope.
    pub(super) async fn is_valid(&self, conn: &mut SqliteConnection) -> ServiceResult<bool> {
        let (sql, token) = match self {
            Self::Session(token) => (FIND_SESSION, token),
            Self::ApiKey(token) => ("SELECT 1 FROM api_keys WHERE token_hash = ?", token),
        };
        let found = sqlx::query(sql).bind(digest(token)).fetch_optional(conn);
        Ok(found.await?.is_some())
    }
}

const FIND_SESSION: &str = "SELECT expires_at FROM sessions \
    WHERE token_hash = ? AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// The expiry time of a session that is still valid.
pub(super) async fn session_expires_at(
    conn: &mut SqliteConnection,
    token: &str,
) -> ServiceResult<Option<String>> {
    sqlx::query_scalar(FIND_SESSION)
        .bind(digest(token))
        .fetch_optional(conn)
        .await
        .map_err(Into::into)
}

async fn add_session(
    conn: &mut SqliteConnection,
    expires_at: Option<&str>,
) -> ServiceResult<String> {
    let token = new_token()?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, expires_at, user_id) \
         VALUES (?, coalesce(?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+30 days')), \
         (SELECT min(id) FROM users WHERE password_hash IS NOT NULL))",
    )
    .bind(digest(&token))
    .bind(expires_at)
    .execute(conn)
    .await?;
    Ok(token)
}

/// Adds a session, deleting the expired ones, and returns its token.
pub(super) async fn insert_session(conn: &mut SqliteConnection) -> ServiceResult<String> {
    sqlx::query("DELETE FROM sessions WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%fZ', 'now')")
        .execute(&mut *conn)
        .await?;
    add_session(conn, None).await
}

/// Adds a session that ends at `expires_at`, and returns its token.
pub(super) async fn insert_session_until(
    conn: &mut SqliteConnection,
    expires_at: &str,
) -> ServiceResult<String> {
    add_session(conn, Some(expires_at)).await
}

impl Service {
    /// Starts a session of 30 days and returns its token, which is not stored. Deletes the
    /// expired sessions. Fails while nobody has a password.
    pub async fn start_session(&self) -> ServiceResult<String> {
        let mut tx = self.begin_write().await?;
        let token = insert_session(&mut tx).await?;
        tx.commit().await?;
        Ok(token)
    }

    /// Starts the session of a sign-in, in one transaction: the password's hash is still
    /// `password_hash`, and `code`, while codes are on, is right and is used up.
    pub(crate) async fn start_session_for(
        &self,
        password_hash: &str,
        code: Option<&str>,
    ) -> Outcome<String> {
        let mut tx = self.begin_write().await?;
        let same = sqlx::query("SELECT 1 FROM users WHERE password_hash = ?")
            .bind(password_hash)
            .fetch_optional(&mut *tx)
            .await?;
        if same.is_none() {
            return Ok(Err(Refusal::Stale));
        }
        let mut used = match use_code(tx, code, Purpose::SignIn, now()?).await? {
            Ok(used) => used,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let token = insert_session(&mut used.tx).await?;
        used.commit().await?;
        Ok(Ok(token))
    }

    /// Whether the token is that of a session neither ended nor expired.
    pub async fn session_is_valid(&self, token: &str) -> ServiceResult<bool> {
        let found = sqlx::query(FIND_SESSION).bind(digest(token));
        Ok(found.fetch_optional(&self.pool).await?.is_some())
    }

    /// Does nothing if there is no such session.
    pub async fn end_session(&self, token: &str) -> ServiceResult<()> {
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(digest(token))
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::db;
    use crate::service::{Refusal, Service, reset_password};

    #[tokio::test]
    async fn a_password_checked_before_a_reset_starts_no_session() {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::connect_sqlite("sqlite::memory:").await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        service
            .set_first_password("the old password")
            .await
            .unwrap();
        let checked = service.verified_password_hash("the old password").await;
        let checked = checked.unwrap().unwrap();
        let started = service.start_session_for(&checked, None).await;
        assert!(started.unwrap().is_ok());

        reset_password(&pool, "the new password").await.unwrap();

        let refused = service.start_session_for(&checked, None).await;
        assert_eq!(refused.unwrap(), Err(Refusal::Stale));
    }
}
