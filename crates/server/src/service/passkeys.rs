//! The stored passkeys. Adding one is checked and written in one transaction.

use prince_inventory_core::{Passkey, PasskeyId, PersonId, validate_name};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use webauthn_rs::prelude::{AuthenticationResult, Passkey as Credential, Uuid};

use super::sessions::{insert_session, insert_session_until, live_session};
use super::{Entity, Outcome, Refusal, Service, ServiceError, ServiceResult};

const MAX_PASSKEYS: i64 = 20;
const COLUMNS: &str = "id, name, host, created_at, last_used_at";

/// What a new passkey of a host is made with.
pub(crate) struct Enrollment {
    /// The same for every passkey of the person.
    pub(crate) user_id: Uuid,
    /// The person's, which the device shows.
    pub(crate) name: String,
    /// Those the person has at the host, so that no device gets a second one.
    pub(crate) present: Vec<Credential>,
}

impl Service {
    /// `person`'s passkeys, by name.
    pub async fn passkeys(&self, person: PersonId) -> ServiceResult<Vec<Passkey>> {
        let sql = sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM passkeys WHERE user_id = ? ORDER BY name"
        ));
        let rows = sqlx::query(sql)
            .bind(person.0)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .iter()
            .map(passkey_from_row)
            .collect::<Result<_, _>>()?)
    }

    /// Whether any passkey of those who can sign in was made at `host`.
    pub(crate) async fn has_credentials(&self, host: &str) -> ServiceResult<bool> {
        let sql = concat!(
            "SELECT EXISTS (SELECT 1 FROM passkeys JOIN users ON users.id = passkeys.user_id \
             WHERE host = ? AND ",
            can_sign_in!(),
            ")"
        );
        let has: bool = sqlx::query_scalar(sql)
            .bind(host)
            .fetch_one(&self.pool)
            .await?;
        Ok(has)
    }

    /// The passkeys made at `host` of those who can sign in, as `webauthn-rs` takes them.
    pub(crate) async fn credentials(&self, host: &str) -> ServiceResult<Vec<Credential>> {
        let sql = concat!(
            "SELECT credential FROM passkeys JOIN users ON users.id = passkeys.user_id \
             WHERE host = ? AND ",
            can_sign_in!()
        );
        let stored = sqlx::query_scalar(sql)
            .bind(host)
            .fetch_all(&self.pool)
            .await?;
        parse_credentials(stored)
    }

    /// The id and name of the passkey with `credential_id`, for warning logs.
    pub(crate) async fn passkey_label(
        &self,
        credential_id: &[u8],
    ) -> ServiceResult<Option<(i64, String)>> {
        let row = sqlx::query("SELECT id, name FROM passkeys WHERE credential_id = ?")
            .bind(credential_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| Ok((row.try_get("id")?, row.try_get("name")?)))
            .transpose()
    }

    /// Starts the session of a sign-in with a passkey, in one transaction: the passkey is still
    /// stored, its person can sign in and its counter has not been passed. Unlocks their codes.
    /// `None` if refused.
    pub(crate) async fn start_session_with_passkey(
        &self,
        result: &AuthenticationResult,
    ) -> ServiceResult<Option<String>> {
        let mut tx = self.begin_write().await?;
        let sql = concat!(
            "SELECT passkeys.id, passkeys.name, credential, counter, user_id FROM passkeys \
             JOIN users ON users.id = passkeys.user_id WHERE credential_id = ? AND ",
            can_sign_in!()
        );
        let stored = sqlx::query(sql)
            .bind(result.cred_id().as_slice())
            .fetch_optional(&mut *tx)
            .await?;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let (last, next) = (stored.try_get::<i64, _>("counter")?, result.counter());
        // A device without a counter always says 0.
        let (id, name): (i64, String) = (stored.try_get("id")?, stored.try_get("name")?);
        if (last > 0 || next > 0) && i64::from(next) <= last {
            tracing::warn!(
                id,
                ?name,
                "passkey refused: its counter did not rise, so it may be copied"
            );
            return Ok(None);
        }
        let credential: String = stored.try_get("credential")?;
        let mut credential: Credential = serde_json::from_str(&credential).map_err(decode_error)?;
        credential.update_credential(result);
        sqlx::query(
            "UPDATE passkeys SET credential = ?, counter = ?, \
             last_used_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?",
        )
        .bind(serde_json::to_string(&credential).map_err(decode_error)?)
        .bind(next)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let person = PersonId(stored.try_get("user_id")?);
        sqlx::query("UPDATE codes SET wrong_in_a_row = 0 WHERE user_id = ?")
            .bind(person.0)
            .execute(&mut *tx)
            .await?;
        let token = insert_session(&mut tx, person).await?;
        tx.commit().await?;
        tracing::info!(id, ?name, "signed in with a passkey");
        Ok(Some(token))
    }

    /// Checks that the session's person could add a passkey named `name` for `host`, and uses up
    /// the code.
    pub(crate) async fn begin_passkey(
        &self,
        session_token: &str,
        code: Option<&str>,
        name: &str,
        host: &str,
    ) -> Outcome<Enrollment> {
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let person = change.person;
        require_room(&mut change.tx, person, name).await?;
        let row = sqlx::query(
            "UPDATE users SET passkey_user_id = coalesce(passkey_user_id, ?) \
             WHERE id = ? RETURNING passkey_user_id, name",
        )
        .bind(Uuid::new_v4().as_bytes().as_slice())
        .bind(person.0)
        .fetch_one(&mut *change.tx)
        .await?;
        let user_id: Vec<u8> = row.try_get("passkey_user_id")?;
        let user_id = Uuid::from_slice(&user_id).map_err(decode_error)?;
        let present =
            sqlx::query_scalar("SELECT credential FROM passkeys WHERE user_id = ? AND host = ?")
                .bind(person.0)
                .bind(host)
                .fetch_all(&mut *change.tx)
                .await?;
        let enrollment = Enrollment {
            user_id,
            name: row.try_get("name")?,
            present: parse_credentials(present)?,
        };
        change.commit().await?;
        Ok(Ok(enrollment))
    }

    /// Stores a passkey, if the session that asked for it is still valid.
    pub(crate) async fn add_passkey(
        &self,
        session_token: &str,
        name: &str,
        host: &str,
        credential: &Credential,
    ) -> Outcome<Passkey> {
        let mut tx = self.begin_write().await?;
        let Some(session) = live_session(&mut *tx, session_token).await? else {
            return Ok(Err(Refusal::Stale));
        };
        let person = session.person.id;
        require_room(&mut tx, person, name).await?;
        let sql = sqlx::AssertSqlSafe(format!(
            "INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
             VALUES (?, ?, ?, ?, ?) RETURNING {COLUMNS}"
        ));
        let row = sqlx::query(sql)
            .bind(person.0)
            .bind(name)
            .bind(host)
            .bind(credential.cred_id().as_slice())
            .bind(serde_json::to_string(credential).map_err(decode_error)?)
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| match &error {
                sqlx::Error::Database(db) if db.is_unique_violation() => {
                    ServiceError::Conflict("this passkey was added already".to_owned())
                }
                _ => error.into(),
            })?;
        let added = row.first().map(passkey_from_row).transpose()?;
        let added = added.ok_or(sqlx::Error::RowNotFound)?;
        tx.commit().await?;
        // `?` keeps a line break in the name from starting a line of its own.
        tracing::info!(id = added.id.0, name = ?added.name, "passkey added");
        Ok(Ok(added))
    }

    /// Removes a passkey of the session's person and ends their every session; the answer is the
    /// token of a new one that ends when the old one would have.
    pub(crate) async fn remove_passkey(
        &self,
        session_token: &str,
        id: PasskeyId,
    ) -> Outcome<String> {
        let mut tx = self.begin_write().await?;
        let Some(session) = live_session(&mut *tx, session_token).await? else {
            return Ok(Err(Refusal::Stale));
        };
        let person = session.person.id;
        let removed =
            sqlx::query("DELETE FROM passkeys WHERE id = ? AND user_id = ? RETURNING name")
                .bind(id.0)
                .bind(person.0)
                .fetch_all(&mut *tx)
                .await?;
        let Some(passkey) = removed.first() else {
            return Err(ServiceError::not_found(Entity::Passkey, id.0));
        };
        let name: String = passkey.try_get("name")?;
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(person.0)
            .execute(&mut *tx)
            .await?;
        let token = insert_session_until(&mut tx, person, &session.expires_at).await?;
        tx.commit().await?;
        tracing::info!(id = id.0, ?name, "passkey removed");
        Ok(Ok(token))
    }
}

/// Fails with a conflict if `person` has a passkey of the name or may keep no more.
async fn require_room(
    conn: &mut SqliteConnection,
    person: PersonId,
    name: &str,
) -> ServiceResult<()> {
    let name = validate_name(name)?;
    let row = sqlx::query(
        "SELECT (SELECT COUNT(*) FROM passkeys WHERE user_id = ?1) AS kept, \
         EXISTS (SELECT 1 FROM passkeys WHERE user_id = ?1 AND name = ?2) AS taken",
    )
    .bind(person.0)
    .bind(&name)
    .fetch_one(conn)
    .await?;
    if row.try_get("taken")? {
        let detail = format!("a passkey named '{name}' already exists");
        return Err(ServiceError::Conflict(detail));
    }
    if row.try_get::<i64, _>("kept")? >= MAX_PASSKEYS {
        let detail = format!("at most {MAX_PASSKEYS} passkeys are kept; remove one first");
        return Err(ServiceError::Conflict(detail));
    }
    Ok(())
}

/// The stored JSON of passkeys, as `webauthn-rs` takes them.
fn parse_credentials(stored: Vec<String>) -> ServiceResult<Vec<Credential>> {
    let credentials = stored.iter().map(|json| serde_json::from_str(json));
    Ok(credentials
        .collect::<Result<_, _>>()
        .map_err(decode_error)?)
}

fn decode_error(error: impl std::error::Error + Send + Sync + 'static) -> sqlx::Error {
    sqlx::Error::Decode(Box::new(error))
}

fn passkey_from_row(row: &SqliteRow) -> Result<Passkey, sqlx::Error> {
    Ok(Passkey {
        id: PasskeyId(row.try_get("id")?),
        name: row.try_get("name")?,
        host: row.try_get("host")?,
        created_at: row.try_get("created_at")?,
        last_used_at: row.try_get("last_used_at")?,
    })
}

#[cfg(test)]
mod tests {
    use url::Url;
    use webauthn_authenticator_rs::WebauthnAuthenticator as _;
    use webauthn_authenticator_rs::softpasskey::SoftPasskey;
    use webauthn_rs::WebauthnBuilder;

    use super::*;
    use crate::db;

    const PASSWORD: &str = "correct horse battery";

    // The test device always counts, but synced passkeys say 0 each time.
    #[tokio::test]
    async fn a_passkey_without_a_counter_signs_in_again() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        service.set_first_password(PASSWORD).await.unwrap();
        let session = service.start_session().await.unwrap();
        let (passkey, id) = new_passkey();
        let added = service.add_passkey(&session, "phone", "localhost", &passkey);
        added.await.unwrap().unwrap();
        let signed = |counter: u32| -> AuthenticationResult {
            serde_json::from_value(serde_json::json!({
                "cred_id": id,
                "needs_update": false,
                "user_verified": true,
                "backup_state": false,
                "backup_eligible": false,
                "counter": counter,
                "extensions": {},
            }))
            .unwrap()
        };

        for counter in [0, 0, 7] {
            let started = service.start_session_with_passkey(&signed(counter)).await;
            assert!(started.unwrap().is_some(), "{counter}");
        }
        for counter in [7, 6, 0] {
            let started = service.start_session_with_passkey(&signed(counter)).await;
            assert!(started.unwrap().is_none(), "{counter}");
        }
    }

    /// A passkey and its ID in base64, as the browser has it.
    fn new_passkey() -> (Credential, serde_json::Value) {
        let origin = Url::parse("http://localhost").unwrap();
        let webauthn = WebauthnBuilder::new("localhost", &origin).unwrap();
        let webauthn = webauthn.build().unwrap();
        let (options, state) = webauthn
            .start_passkey_registration(Uuid::new_v4(), "admin", "admin", None)
            .unwrap();
        let made = SoftPasskey::new(true).do_registration(origin, options);
        let made = made.unwrap();
        let passkey = webauthn.finish_passkey_registration(&made, &state);
        let id = serde_json::to_value(&made).unwrap()["id"].clone();
        (passkey.unwrap(), id)
    }

    // Over HTTP the gate refuses an ended session first; this is one that ends after it.
    #[tokio::test]
    async fn an_ended_session_removes_no_passkey() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        service.set_first_password(PASSWORD).await.unwrap();
        sqlx::query(
            "INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
             VALUES (1, 'phone', 'localhost', x'01', '{}')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let session = service.start_session().await.unwrap();
        service.end_session(&session).await.unwrap();

        let removed = service.remove_passkey(&session, PasskeyId(1)).await;

        assert!(matches!(removed, Ok(Err(Refusal::Stale))));
        assert_eq!(service.passkeys(PersonId(1)).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn removing_a_passkey_keeps_the_sessions_expiry() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        service.set_first_password(PASSWORD).await.unwrap();
        sqlx::query(
            "INSERT INTO passkeys (user_id, name, host, credential_id, credential) \
             VALUES (1, 'phone', 'localhost', x'01', '{}')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let session = service.start_session().await.unwrap();
        let expected: String = sqlx::query_scalar(
            "UPDATE sessions SET expires_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 day') \
             WHERE token_hash = ? RETURNING expires_at",
        )
        .bind(crate::token::digest(&session))
        .fetch_one(&pool)
        .await
        .unwrap();

        let replacement = service
            .remove_passkey(&session, PasskeyId(1))
            .await
            .unwrap()
            .unwrap();

        let actual: String =
            sqlx::query_scalar("SELECT expires_at FROM sessions WHERE token_hash = ?")
                .bind(crate::token::digest(&replacement))
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(actual, expected);
    }
}
