use sqlx::sqlite::SqliteConnection;

use super::{Service, ServiceResult};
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

const FIND_SESSION: &str = "SELECT 1 FROM sessions \
    WHERE token_hash = ? AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

impl Service {
    /// Starts a session of 30 days and returns its token, which is not stored. Deletes the
    /// expired sessions.
    pub async fn start_session(&self) -> ServiceResult<String> {
        let token = new_token()?;
        self.insert_session(&token, None).await?;
        Ok(token)
    }

    /// As [`Service::start_session`], unless the password's hash is no longer `password_hash`.
    pub(crate) async fn start_session_for(
        &self,
        password_hash: &str,
    ) -> ServiceResult<Option<String>> {
        let token = new_token()?;
        let started = self.insert_session(&token, Some(password_hash)).await?;
        Ok(started.then_some(token))
    }

    async fn insert_session(
        &self,
        token: &str,
        password_hash: Option<&str>,
    ) -> ServiceResult<bool> {
        let mut tx = self.begin_write().await?;
        sqlx::query(
            "DELETE FROM sessions WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .execute(&mut *tx)
        .await?;
        let inserted = sqlx::query(
            "INSERT INTO sessions (token_hash, expires_at) \
             SELECT ?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+30 days') \
             WHERE ?2 IS NULL OR EXISTS (SELECT 1 FROM admin WHERE password_hash = ?2)",
        )
        .bind(digest(token))
        .bind(password_hash)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(inserted.rows_affected() == 1)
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
    use crate::service::{Service, reset_password};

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
        assert!(service.start_session_for(&checked).await.unwrap().is_some());

        reset_password(&pool, "the new password").await.unwrap();

        assert_eq!(service.start_session_for(&checked).await.unwrap(), None);
    }
}
