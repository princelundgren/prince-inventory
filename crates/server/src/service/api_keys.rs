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
        let name = validate_name(&draft.name)?;
        let token = format!("{PREFIX}{}", new_token()?);
        let row = sqlx::query(
            "INSERT INTO api_keys (name, scope, token_hash) VALUES (?, ?, ?) \
             RETURNING id, name, scope, created_at",
        )
        .bind(&name)
        .bind(draft.scope.as_str())
        .bind(digest(&token))
        .fetch_one(&self.pool)
        .await
        .map_err(|error| match &error {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ServiceError::Conflict(format!("an API key named '{name}' already exists"))
            }
            _ => error.into(),
        })?;
        let key = key_from_row(&row)?;
        Ok(NewApiKey { key, token })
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
        let deleted = sqlx::query("DELETE FROM api_keys WHERE id = ?")
            .bind(id.0)
            .execute(&self.pool)
            .await?;
        if deleted.rows_affected() == 0 {
            return Err(ServiceError::not_found(Entity::ApiKey, id.0));
        }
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
