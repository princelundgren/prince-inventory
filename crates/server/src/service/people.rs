//! What a person changes about themselves.

use prince_inventory_core::{Person, PersonId, validate_name};
use sqlx::sqlite::SqliteConnection;

use super::admin::hash;
use super::codes::Outcome;
use super::sessions::{insert_session_until, live_session};
use super::{Refusal, Service, ServiceError, ServiceResult};

impl Service {
    /// Stores `new_password` for the session's person and ends their every session, if the
    /// stored hash is still `checked_hash`; the answer is the token of a new one that ends when
    /// the old one would have. `code`, while their codes are on, is used up.
    pub(crate) async fn change_password(
        &self,
        session_token: &str,
        code: Option<&str>,
        checked_hash: &str,
        new_password: &str,
    ) -> Outcome<String> {
        // Before the transaction: it takes a while, and a refused password must not use a code.
        let new_hash = hash(new_password).await?;
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let Some(session) = live_session(&mut *change.tx, session_token).await? else {
            return Ok(Err(Refusal::Stale));
        };
        let replaced =
            sqlx::query("UPDATE users SET password_hash = ? WHERE id = ? AND password_hash = ?")
                .bind(new_hash)
                .bind(change.person.0)
                .bind(checked_hash)
                .execute(&mut *change.tx)
                .await?;
        if replaced.rows_affected() == 0 {
            return Ok(Err(Refusal::Stale));
        }
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(change.person.0)
            .execute(&mut *change.tx)
            .await?;
        let token =
            insert_session_until(&mut change.tx, change.person, &session.expires_at).await?;
        change.commit().await?;
        tracing::info!("password changed");
        Ok(Ok(token))
    }

    /// Renames the session's person. Fails with a conflict if another person has the name,
    /// ignoring case, removed people included.
    pub(crate) async fn rename(&self, session: &str, name: &str) -> ServiceResult<Person> {
        let name = validate_name(name)?;
        let mut tx = self.begin_write().await?;
        let live = live_session(&mut *tx, session).await?;
        let id = live.ok_or(ServiceError::CallerGone)?.person.id;
        sqlx::query("UPDATE users SET name = ?, name_key = ? WHERE id = ?")
            .bind(&name)
            .bind(name.to_lowercase())
            .bind(id.0)
            .execute(&mut *tx)
            .await
            .map_err(|error| match error {
                sqlx::Error::Database(db) if db.is_unique_violation() => {
                    ServiceError::Conflict(format!("a person named '{name}' already exists"))
                }
                error => error.into(),
            })?;
        tx.commit().await?;
        Ok(Person { id, name })
    }
}

/// The person named `name`, ignoring case, removed ones included, with the name as stored.
pub(super) async fn person_named(
    conn: &mut SqliteConnection,
    name: &str,
) -> ServiceResult<(PersonId, String)> {
    let found: Option<(i64, String)> =
        sqlx::query_as("SELECT id, name FROM users WHERE name_key = ?")
            .bind(name.trim().to_lowercase())
            .fetch_optional(conn)
            .await?;
    let (id, name) = found.ok_or_else(|| {
        ServiceError::Conflict(format!("there is no person named '{}'", name.trim()))
    })?;
    Ok((PersonId(id), name))
}
