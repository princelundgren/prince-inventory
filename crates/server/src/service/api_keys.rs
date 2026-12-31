use prince_inventory_core::{
    ApiKey, ApiKeyDraft, ApiKeyId, NewApiKey, PersonId, Scope, validate_name,
};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::{Credential, Entity, Outcome, Refusal, Service, ServiceError, ServiceResult};
use crate::token::{digest, new_token};

/// Marks a token as an API key of this server, for people and secret scanners.
const PREFIX: &str = "pinv_";

impl Service {
    /// Creates a key that belongs to nobody. Fails with a conflict if a key has the name already.
    /// The token is not stored, so the answer is the only place it appears.
    pub async fn create_api_key(&self, draft: &ApiKeyDraft) -> ServiceResult<NewApiKey> {
        let name = validate_name(&draft.name)?;
        let mut conn = self.pool.acquire().await?;
        let new = insert_key(&mut conn, &name, draft.scope, None).await?;
        log_created(&new.key);
        Ok(new)
    }

    /// As [`Service::create_api_key`], for a change asked for with a session, whose person the key
    /// belongs to.
    pub(crate) async fn create_api_key_for_session(
        &self,
        session_token: &str,
        code: Option<&str>,
        draft: &ApiKeyDraft,
    ) -> Outcome<NewApiKey> {
        let name = validate_name(&draft.name)?;
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let new = insert_key(&mut change.tx, &name, draft.scope, Some(change.person)).await?;
        change.commit().await?;
        log_created(&new.key);
        Ok(Ok(new))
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
        let mut conn = self.pool.acquire().await?;
        let revoked = delete_key(&mut conn, id).await?;
        log_revoked(id, &revoked);
        Ok(())
    }

    /// As [`Service::revoke_api_key`], for a change asked for with a session.
    pub(crate) async fn revoke_api_key_for_session(
        &self,
        session_token: &str,
        id: ApiKeyId,
    ) -> Outcome<()> {
        let mut tx = self.begin_write().await?;
        let session = Credential::Session(session_token.to_owned());
        if !session.is_valid(&mut tx).await? {
            return Ok(Err(Refusal::Stale));
        }
        let revoked = delete_key(&mut tx, id).await?;
        tx.commit().await?;
        log_revoked(id, &revoked);
        Ok(Ok(()))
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

async fn insert_key(
    conn: &mut SqliteConnection,
    name: &str,
    scope: Scope,
    owner: Option<PersonId>,
) -> ServiceResult<NewApiKey> {
    let token = format!("{PREFIX}{}", new_token()?);
    // All rows are fetched, so that the statement ends and a failure to commit is seen.
    let added = sqlx::query(
        "INSERT INTO api_keys (name, scope, token_hash, user_id) VALUES (?, ?, ?, ?) \
         RETURNING id, name, scope, created_at",
    )
    .bind(name)
    .bind(scope.as_str())
    .bind(digest(&token))
    .bind(owner.map(|person| person.0))
    .fetch_all(conn)
    .await
    .map_err(|error| match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ServiceError::Conflict(format!("an API key named '{name}' already exists"))
        }
        _ => error.into(),
    })?;
    let key = added.first().map(key_from_row).transpose()?;
    let key = key.ok_or(sqlx::Error::RowNotFound)?;
    Ok(NewApiKey { key, token })
}

/// Deletes the key and returns what it was.
async fn delete_key(conn: &mut SqliteConnection, id: ApiKeyId) -> ServiceResult<ApiKey> {
    // All rows are fetched, as for a new key.
    let deleted =
        sqlx::query("DELETE FROM api_keys WHERE id = ? RETURNING id, name, scope, created_at")
            .bind(id.0)
            .fetch_all(conn)
            .await?;
    let key = deleted.first().map(key_from_row).transpose()?;
    key.ok_or_else(|| ServiceError::not_found(Entity::ApiKey, id.0))
}

fn log_revoked(id: ApiKeyId, key: &ApiKey) {
    // `?` keeps a line break in the name from starting a line of its own.
    tracing::info!(id = id.0, name = ?key.name, scope = %key.scope.as_str(), "API key revoked");
}

fn log_created(key: &ApiKey) {
    // `?` keeps a line break in the name from starting a line of its own.
    tracing::info!(
        id = key.id.0,
        name = ?key.name,
        scope = %key.scope.as_str(),
        "API key created"
    );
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
    use crate::service::{Refusal, Service};

    async fn service() -> (Service, SqlitePool, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        // A session needs a person.
        service
            .set_first_password("correct horse battery")
            .await
            .unwrap();
        (service, pool, dir)
    }

    async fn assert_creates_no_key(service: &Service, session: &str) {
        let draft = ApiKeyDraft {
            name: "intruder".to_owned(),
            scope: Scope::Manage,
        };

        let created = service
            .create_api_key_for_session(session, None, &draft)
            .await;

        assert_eq!(created.unwrap().unwrap_err(), Refusal::Stale);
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
