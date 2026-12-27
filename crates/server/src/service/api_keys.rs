use prince_inventory_core::{ApiKey, ApiKeyDraft, ApiKeyId, NewApiKey, Scope, validate_name};
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use super::{Entity, Service, ServiceError, ServiceResult};
use crate::token::{digest, new_token};

/// Marks a token as an API key of this server, for people and secret scanners.
const PREFIX: &str = "pinv_";

impl Service {
    /// Fails with a conflict if a key has the name already. The token is not stored, so the
    /// answer is the only place it appears.
    pub async fn create_api_key(&self, draft: &ApiKeyDraft) -> ServiceResult<NewApiKey> {
        let new = self.insert_api_key(draft, None).await?;
        Ok(new.ok_or(sqlx::Error::RowNotFound)?)
    }

    /// As [`Service::create_api_key`], unless the session of `session_token` has ended.
    pub(crate) async fn create_api_key_for_session(
        &self,
        session_token: &str,
        draft: &ApiKeyDraft,
    ) -> ServiceResult<Option<NewApiKey>> {
        self.insert_api_key(draft, Some(session_token)).await
    }

    async fn insert_api_key(
        &self,
        draft: &ApiKeyDraft,
        session_token: Option<&str>,
    ) -> ServiceResult<Option<NewApiKey>> {
        let name = validate_name(&draft.name)?;
        let token = format!("{PREFIX}{}", new_token()?);
        // All rows are fetched, so that the statement ends and a failure to commit is seen.
        let added = sqlx::query(
            "INSERT INTO api_keys (name, scope, token_hash) \
             SELECT ?1, ?2, ?3 WHERE ?4 IS NULL OR EXISTS (SELECT 1 FROM sessions \
             WHERE token_hash = ?4 AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) \
             RETURNING id, name, scope, created_at",
        )
        .bind(&name)
        .bind(draft.scope.as_str())
        .bind(digest(&token))
        .bind(session_token.map(digest))
        .fetch_all(&self.pool)
        .await
        .map_err(|error| match &error {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ServiceError::Conflict(format!("an API key named '{name}' already exists"))
            }
            _ => error.into(),
        })?;
        let key = added.first().map(key_from_row).transpose()?;
        if let Some(key) = &key {
            // `?` keeps a line break in the name from starting a line of its own.
            tracing::info!(
                id = key.id.0,
                name = ?key.name,
                scope = %key.scope.as_str(),
                "API key created"
            );
        }
        Ok(key.map(|key| NewApiKey { key, token }))
    }

    /// Every API key, by name.
    pub async fn list_api_keys(&self) -> ServiceResult<Vec<ApiKey>> {
        let rows = sqlx::query("SELECT id, name, scope, created_at FROM api_keys ORDER BY name")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.iter().map(key_from_row).collect::<Result<_, _>>()?)
    }

    /// Deletes the key, so that its token stops working.
    pub async fn revoke_api_key(&self, id: ApiKeyId) -> ServiceResult<()> {
        // All rows are fetched, as for a new key.
        let deleted = sqlx::query("DELETE FROM api_keys WHERE id = ? RETURNING name, scope")
            .bind(id.0)
            .fetch_all(&self.pool)
            .await?;
        let Some(key) = deleted.first() else {
            return Err(ServiceError::not_found(Entity::ApiKey, id.0));
        };
        let name: String = key.try_get("name")?;
        let scope: String = key.try_get("scope")?;
        tracing::info!(id = id.0, ?name, %scope, "API key revoked");
        Ok(())
    }

    /// The scope of the key with this token, if there is one.
    pub async fn scope_of_api_key(&self, token: &str) -> ServiceResult<Option<Scope>> {
        let scope: Option<String> =
            sqlx::query_scalar("SELECT scope FROM api_keys WHERE token_hash = ?")
                .bind(digest(token))
                .fetch_optional(&self.pool)
                .await?;
        Ok(scope.map(|scope| scope_from_column(&scope)).transpose()?)
    }
}

fn scope_from_column(name: &str) -> Result<Scope, sqlx::Error> {
    [Scope::Read, Scope::Write, Scope::Manage]
        .into_iter()
        .find(|scope| scope.as_str() == name)
        .ok_or_else(|| sqlx::Error::Decode(format!("unknown scope '{name}'").into()))
}

fn key_from_row(row: &SqliteRow) -> Result<ApiKey, sqlx::Error> {
    Ok(ApiKey {
        id: ApiKeyId(row.try_get("id")?),
        name: row.try_get("name")?,
        scope: scope_from_column(row.try_get("scope")?)?,
        created_at: row.try_get("created_at")?,
    })
}

#[cfg(test)]
mod tests {
    use prince_inventory_core::{ApiKeyDraft, Scope};
    use sqlx::SqlitePool;
    use tempfile::TempDir;

    use crate::db;
    use crate::service::Service;

    async fn service() -> (Service, SqlitePool, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        (service, pool, dir)
    }

    async fn assert_creates_no_key(service: &Service, session: &str) {
        let draft = ApiKeyDraft {
            name: "intruder".to_owned(),
            scope: Scope::Manage,
        };

        let created = service.create_api_key_for_session(session, &draft).await;

        assert!(created.unwrap().is_none());
        assert!(service.list_api_keys().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_change_that_cannot_be_committed_is_an_error() {
        let (service, pool, _dir) = service().await;
        let draft = |name: &str| ApiKeyDraft {
            name: name.to_owned(),
            scope: Scope::Read,
        };
        let kept = service.create_api_key(&draft("kept")).await.unwrap().key;
        // A deferred reference to nothing is refused by the commit, not by the statement.
        for sql in [
            "CREATE TABLE broken (id INTEGER REFERENCES items (id) DEFERRABLE INITIALLY DEFERRED)",
            "CREATE TRIGGER on_insert AFTER INSERT ON api_keys BEGIN INSERT INTO broken VALUES (9); END",
            "CREATE TRIGGER on_delete AFTER DELETE ON api_keys BEGIN INSERT INTO broken VALUES (9); END",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        let created = service.create_api_key(&draft("lost")).await;
        let revoked = service.revoke_api_key(kept.id).await;

        assert!(created.is_err());
        assert!(revoked.is_err());
        assert_eq!(service.list_api_keys().await.unwrap(), [kept]);
    }

    // The routes ask for the caller before this, so only here can the session end in between.
    #[tokio::test]
    async fn an_ended_session_creates_no_key() {
        let (service, _pool, _dir) = service().await;
        let session = service.start_session().await.unwrap();
        service.end_session(&session).await.unwrap();

        assert_creates_no_key(&service, &session).await;
    }

    #[tokio::test]
    async fn an_expired_session_creates_no_key() {
        let (service, pool, _dir) = service().await;
        let session = service.start_session().await.unwrap();
        sqlx::query("UPDATE sessions SET expires_at = '2000-01-01T00:00:00.000Z'")
            .execute(&pool)
            .await
            .unwrap();

        assert_creates_no_key(&service, &session).await;
    }
}
