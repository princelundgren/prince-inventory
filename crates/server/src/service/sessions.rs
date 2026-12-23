use super::{Service, ServiceResult};
use crate::token::{digest, new_token};

impl Service {
    /// Starts a session of 30 days and returns its token, which is not stored. Deletes the
    /// expired sessions.
    pub async fn start_session(&self) -> ServiceResult<String> {
        let token = new_token()?;
        let mut tx = self.begin_write().await?;
        sqlx::query(
            "DELETE FROM sessions WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO sessions (token_hash, expires_at) \
             VALUES (?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+30 days'))",
        )
        .bind(digest(&token))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(token)
    }

    /// Whether the token is that of a session neither ended nor expired.
    pub async fn session_is_valid(&self, token: &str) -> ServiceResult<bool> {
        let found = sqlx::query(
            "SELECT 1 FROM sessions \
             WHERE token_hash = ? AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .bind(digest(token))
        .fetch_optional(&self.pool)
        .await?;
        Ok(found.is_some())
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
