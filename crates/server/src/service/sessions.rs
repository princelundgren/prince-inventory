use prince_inventory_core::{Person, PersonId};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteExecutor};

use super::admin::first_person;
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
        match self {
            Self::Session(_) => Ok(self.person(conn).await?.is_some()),
            Self::ApiKey(token) => {
                let found = sqlx::query("SELECT 1 FROM api_keys WHERE token_hash = ?")
                    .bind(digest(token))
                    .fetch_optional(conn);
                Ok(found.await?.is_some())
            }
        }
    }

    /// Whose session or key it is. `None` if that is gone, or for a key without an owner.
    pub(crate) async fn person(
        &self,
        conn: &mut SqliteConnection,
    ) -> ServiceResult<Option<PersonId>> {
        match self {
            Self::Session(token) => {
                let session = live_session(conn, token).await?;
                Ok(session.map(|session| session.person.id))
            }
            Self::ApiKey(token) => {
                let owner: Option<Option<i64>> =
                    sqlx::query_scalar("SELECT user_id FROM api_keys WHERE token_hash = ?")
                        .bind(digest(token))
                        .fetch_optional(conn)
                        .await?;
                Ok(owner.flatten().map(PersonId))
            }
        }
    }
}

/// A session neither ended nor expired, of a person who can still sign in.
pub(super) struct LiveSession {
    pub(super) person: Person,
    pub(super) expires_at: String,
}

pub(super) async fn live_session(
    executor: impl SqliteExecutor<'_>,
    token: &str,
) -> ServiceResult<Option<LiveSession>> {
    let sql = concat!(
        "SELECT users.id, users.name, sessions.expires_at FROM sessions \
         JOIN users ON users.id = sessions.user_id WHERE sessions.token_hash = ? \
         AND sessions.expires_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now') AND ",
        can_sign_in!()
    );
    let row = sqlx::query(sql)
        .bind(digest(token))
        .fetch_optional(executor)
        .await?;
    row.map(|row| {
        let person = Person {
            id: PersonId(row.try_get("id")?),
            name: row.try_get("name")?,
        };
        Ok(LiveSession {
            person,
            expires_at: row.try_get("expires_at")?,
        })
    })
    .transpose()
}

async fn add_session(
    conn: &mut SqliteConnection,
    person: PersonId,
    expires_at: Option<&str>,
) -> ServiceResult<String> {
    let token = new_token()?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, expires_at, user_id) \
         VALUES (?, coalesce(?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+30 days')), ?)",
    )
    .bind(digest(&token))
    .bind(expires_at)
    .bind(person.0)
    .execute(conn)
    .await?;
    Ok(token)
}

/// Adds a session, deleting the expired ones, and returns its token.
pub(super) async fn insert_session(
    conn: &mut SqliteConnection,
    person: PersonId,
) -> ServiceResult<String> {
    sqlx::query("DELETE FROM sessions WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%fZ', 'now')")
        .execute(&mut *conn)
        .await?;
    add_session(conn, person, None).await
}

/// Adds a session that ends at `expires_at`, and returns its token.
pub(super) async fn insert_session_until(
    conn: &mut SqliteConnection,
    person: PersonId,
    expires_at: &str,
) -> ServiceResult<String> {
    add_session(conn, person, Some(expires_at)).await
}

impl Service {
    /// Starts a session of 30 days for the person with the lowest ID who can sign in, and
    /// returns its token, which is not stored. Deletes the expired sessions. Fails while nobody
    /// can sign in.
    pub async fn start_session(&self) -> ServiceResult<String> {
        let person = first_person(&self.pool).await?;
        self.start_session_of(person.ok_or(sqlx::Error::RowNotFound)?)
            .await
    }

    /// As [`Service::start_session`], for `person`.
    pub async fn start_session_of(&self, person: PersonId) -> ServiceResult<String> {
        let mut tx = self.begin_write().await?;
        let token = insert_session(&mut tx, person).await?;
        tx.commit().await?;
        Ok(token)
    }

    /// Starts the session of a sign-in, in one transaction: `person` can still sign in, their
    /// password's hash is still `password_hash`, and `code`, while their codes are on, is right
    /// and is used up.
    pub(crate) async fn start_session_for(
        &self,
        person: PersonId,
        password_hash: &str,
        code: Option<&str>,
    ) -> Outcome<String> {
        let mut tx = self.begin_write().await?;
        let sql = concat!(
            "SELECT 1 FROM users WHERE id = ? AND password_hash = ? AND ",
            can_sign_in!()
        );
        let same = sqlx::query(sql)
            .bind(person.0)
            .bind(password_hash)
            .fetch_optional(&mut *tx)
            .await?;
        if same.is_none() {
            return Ok(Err(Refusal::Stale));
        }
        let mut used = match use_code(tx, person, code, Purpose::SignIn, now()?).await? {
            Ok(used) => used,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let token = insert_session(&mut used.tx, person).await?;
        used.commit().await?;
        Ok(Ok(token))
    }

    /// Whether the token is that of a session neither ended nor expired.
    pub async fn session_is_valid(&self, token: &str) -> ServiceResult<bool> {
        Ok(live_session(&self.pool, token).await?.is_some())
    }

    /// Whose the session is, if it is valid.
    pub async fn session_person(&self, token: &str) -> ServiceResult<Option<Person>> {
        let session = live_session(&self.pool, token).await?;
        Ok(session.map(|session| session.person))
    }

    /// Whose session or key a request came with, if it has one with an owner.
    pub(crate) async fn person_of(
        &self,
        credential: Option<Credential>,
    ) -> ServiceResult<Option<PersonId>> {
        let Some(credential) = credential else {
            return Ok(None);
        };
        credential.person(&mut *self.pool.acquire().await?).await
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
    use prince_inventory_core::PersonId;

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
        let ann = PersonId(1);
        let checked = service
            .verified_password_hash(ann, "the old password")
            .await;
        let checked = checked.unwrap().unwrap();
        let started = service.start_session_for(ann, &checked, None).await;
        assert!(started.unwrap().is_ok());

        reset_password(&pool, None, "the new password")
            .await
            .unwrap();

        let refused = service.start_session_for(ann, &checked, None).await;
        assert_eq!(refused.unwrap(), Err(Refusal::Stale));
    }
}
