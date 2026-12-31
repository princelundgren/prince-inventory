//! What a person changes about themselves.

use prince_inventory_core::{Person, validate_name};

use super::sessions::live_session;
use super::{Service, ServiceError, ServiceResult};

impl Service {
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
