//! People: listing and adding them, joining by a link, what one changes about themselves, finding
//! one by name and removing one.

use prince_inventory_core::{
    FilterButton, FilterButtons, JoinLink, MAX_ARCHIVE_PEOPLE, Person, PersonId, PersonSummary,
    validate_name,
};
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnection;
use sqlx::types::Json;

use super::admin::hash;
use super::codes::Outcome;
use super::sessions::{insert_session, insert_session_until, live_session};
use super::{Entity, Refusal, Service, ServiceError, ServiceResult};
use crate::token::{digest, new_token};

/// No more people are added while this many are not removed.
const MAX_PEOPLE: i64 = 20;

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
            .map_err(|error| name_taken(error, &name))?;
        tx.commit().await?;
        Ok(Person { id, name })
    }

    /// The filter buttons the session's person chose.
    pub(crate) async fn filter_buttons(&self, session: &str) -> ServiceResult<FilterButtons> {
        // One transaction, so that a removal cannot come between the two reads.
        let mut tx = self.pool.begin().await?;
        let live = live_session(&mut *tx, session).await?;
        let id = live.ok_or(ServiceError::CallerGone)?.person.id;
        let stored: Option<Json<Vec<FilterButton>>> =
            sqlx::query_scalar("SELECT filter_buttons FROM users WHERE id = ?")
                .bind(id.0)
                .fetch_one(&mut *tx)
                .await?;
        tx.commit().await?;
        Ok(FilterButtons {
            filters: stored.map(|Json(filters)| filters),
        })
    }

    /// Stores the filter buttons of the session's person; `None` takes their choice back.
    pub(crate) async fn set_filter_buttons(
        &self,
        session: &str,
        buttons: FilterButtons,
    ) -> ServiceResult<FilterButtons> {
        buttons.check()?;
        let mut tx = self.begin_write().await?;
        let live = live_session(&mut *tx, session).await?;
        let id = live.ok_or(ServiceError::CallerGone)?.person.id;
        sqlx::query("UPDATE users SET filter_buttons = ? WHERE id = ?")
            .bind(buttons.filters.as_ref().map(Json))
            .bind(id.0)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(buttons)
    }

    /// Everyone who is not removed, by name.
    pub(crate) async fn list_people(&self) -> ServiceResult<Vec<PersonSummary>> {
        let people: Vec<(i64, String, bool)> = sqlx::query_as(
            "SELECT id, name, password_hash IS NOT NULL FROM users \
             WHERE removed_at IS NULL ORDER BY name_key",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(people
            .into_iter()
            .map(|(id, name, joined)| PersonSummary {
                id: PersonId(id),
                name,
                joined,
            })
            .collect())
    }

    /// Adds a person named `name`, who cannot sign in until they use the link this returns.
    /// `code`, while the codes of the session's person are on, is used up. Fails with a conflict
    /// if anyone has the name, ignoring case, removed people included, if 20 people are not
    /// removed, or if there are as many people, removed ones included, as an export can list.
    pub(crate) async fn add_person(
        &self,
        session_token: &str,
        code: Option<&str>,
        name: &str,
    ) -> Outcome<JoinLink> {
        let name = validate_name(name)?;
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let (all, present): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COUNT(*) FILTER (WHERE removed_at IS NULL) FROM users",
        )
        .fetch_one(&mut *change.tx)
        .await?;
        if present >= MAX_PEOPLE {
            let detail = format!("at most {MAX_PEOPLE} people can be added");
            return Err(ServiceError::Conflict(detail));
        }
        if all >= MAX_ARCHIVE_PEOPLE as i64 {
            let detail = format!(
                "nobody is added once there are {MAX_ARCHIVE_PEOPLE} people, removed ones \
                 included, since an export could not list more"
            );
            return Err(ServiceError::Conflict(detail));
        }
        let id =
            sqlx::query_scalar("INSERT INTO users (name, name_key) VALUES (?, ?) RETURNING id")
                .bind(&name)
                .bind(name.to_lowercase())
                .fetch_one(&mut *change.tx)
                .await
                .map_err(|error| name_taken(error, &name))?;
        let person = Person {
            id: PersonId(id),
            name,
        };
        let link = make_join_link(&mut change.tx, person, change.person).await?;
        change.commit().await?;
        // `?` keeps a line break in the name from starting a line of its own.
        tracing::info!(id = link.person.id.0, name = ?link.person.name, "person added");
        Ok(Ok(link))
    }

    /// Whose link `token` is, if it still works: not used, expired or replaced, and its person has
    /// not joined and is not removed.
    pub(crate) async fn joining_name(&self, token: &str) -> ServiceResult<Option<String>> {
        let name = sqlx::query_scalar(
            "SELECT users.name FROM join_links JOIN users ON users.id = join_links.user_id \
             WHERE join_links.token_hash = ? \
             AND join_links.expires_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now') \
             AND users.password_hash IS NULL AND users.removed_at IS NULL",
        )
        .bind(digest(token))
        .fetch_optional(&self.pool)
        .await?;
        Ok(name)
    }

    /// Uses up the link of `token`, makes `password` its person's, ends `old_session` and returns
    /// the token of a new session of theirs. `None`, with nothing changed, if the link no longer
    /// works.
    pub(crate) async fn join(
        &self,
        token: &str,
        password: &str,
        old_session: Option<&str>,
    ) -> ServiceResult<Option<String>> {
        // Before the transaction: it takes a while, and a refused password must leave the link.
        let hash = hash(password).await?;
        let mut tx = self.begin_write().await?;
        let person: Option<i64> = sqlx::query_scalar(
            "DELETE FROM join_links WHERE token_hash = ? \
             AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now') RETURNING user_id",
        )
        .bind(digest(token))
        .fetch_optional(&mut *tx)
        .await?;
        let Some(person) = person.map(PersonId) else {
            return Ok(None);
        };
        let joined = sqlx::query(
            "UPDATE users SET password_hash = ? \
             WHERE id = ? AND password_hash IS NULL AND removed_at IS NULL",
        )
        .bind(hash)
        .bind(person.0)
        .execute(&mut *tx)
        .await?;
        if joined.rows_affected() == 0 {
            return Ok(None);
        }
        if let Some(old_session) = old_session {
            sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
                .bind(digest(old_session))
                .execute(&mut *tx)
                .await?;
        }
        let session = insert_session(&mut tx, person).await?;
        tx.commit().await?;
        tracing::info!(id = person.0, "joined by a link");
        Ok(Some(session))
    }

    /// A new link for `person`, which ends the one they had. `code`, while the codes of the
    /// session's person are on, is used up. Fails with a conflict once `person` has joined or
    /// been removed.
    pub(crate) async fn new_join_link(
        &self,
        session_token: &str,
        code: Option<&str>,
        person: PersonId,
    ) -> Outcome<JoinLink> {
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let found: Option<(String, bool)> = sqlx::query_as(
            "SELECT name, password_hash IS NOT NULL OR removed_at IS NOT NULL \
             FROM users WHERE id = ?",
        )
        .bind(person.0)
        .fetch_optional(&mut *change.tx)
        .await?;
        let (name, settled) = found.ok_or(ServiceError::not_found(Entity::Person, person.0))?;
        if settled {
            let detail = format!("{name} has joined or been removed, so gets no link");
            return Err(ServiceError::Conflict(detail));
        }
        let person = Person { id: person, name };
        let link = make_join_link(&mut change.tx, person, change.person).await?;
        change.commit().await?;
        tracing::info!(id = link.person.id.0, name = ?link.person.name, "join link made");
        Ok(Ok(link))
    }

    /// Removes `person`, as [`remove_person`] does. `code`, while the codes of the session's
    /// person are on, is used up. Fails with a conflict for the session's own person.
    pub(crate) async fn remove_person_for_session(
        &self,
        session_token: &str,
        code: Option<&str>,
        person: PersonId,
    ) -> Outcome<()> {
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        // So that whoever removes stays, and someone can still sign in.
        if person == change.person {
            let detail = "you cannot remove yourself".to_owned();
            return Err(ServiceError::Conflict(detail));
        }
        let name = remove_person(&mut change.tx, person).await?;
        change.commit().await?;
        tracing::info!(id = person.0, name = ?name, "person removed");
        Ok(Ok(()))
    }
}

/// The error of writing `name`, which is unique among all people.
fn name_taken(error: sqlx::Error, name: &str) -> ServiceError {
    match error {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ServiceError::Conflict(format!("a person named '{name}' already exists"))
        }
        error => error.into(),
    }
}

/// Stores a new link for `person`, which ends the one they had. It works for 24 hours.
async fn make_join_link(
    conn: &mut SqliteConnection,
    person: Person,
    created_by: PersonId,
) -> ServiceResult<JoinLink> {
    let token = new_token()?;
    let expires_at = sqlx::query_scalar(
        "INSERT INTO join_links (user_id, token_hash, expires_at, created_by) \
         VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+24 hours'), ?) \
         ON CONFLICT (user_id) DO UPDATE SET token_hash = excluded.token_hash, \
         expires_at = excluded.expires_at, created_by = excluded.created_by \
         RETURNING expires_at",
    )
    .bind(person.id.0)
    .bind(digest(&token))
    .bind(created_by.0)
    .fetch_one(conn)
    .await?;
    Ok(JoinLink {
        person,
        token,
        expires_at,
    })
}

/// Removes the person named `name`, ignoring case, as [`remove_person`] does, and returns the name
/// as stored.
pub async fn remove_person_named(pool: &SqlitePool, name: &str) -> ServiceResult<String> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let (person, stored) = person_named(&mut tx, name).await?;
    remove_person(&mut tx, person).await?;
    tx.commit().await?;
    Ok(stored)
}

/// Deletes the person's password, codes, passkeys, sessions, API keys, filter buttons, join link
/// and the links they made, and keeps their name.
/// One who never joined and wrote no comment is deleted outright. Returns their name. Fails with
/// a conflict for one already removed and for the only person who can sign in. `conn` must be in
/// a write transaction.
pub(crate) async fn remove_person(
    conn: &mut SqliteConnection,
    person: PersonId,
) -> ServiceResult<String> {
    let sql = concat!(
        "SELECT name, removed_at IS NOT NULL, password_hash IS NOT NULL, \
         EXISTS (SELECT 1 FROM users WHERE id != ?1 AND ",
        can_sign_in!(),
        ") FROM users WHERE id = ?1"
    );
    let found: Option<(String, bool, bool, bool)> = sqlx::query_as(sql)
        .bind(person.0)
        .fetch_optional(&mut *conn)
        .await?;
    let (name, removed, joined, others_can_sign_in) =
        found.ok_or(ServiceError::not_found(Entity::Person, person.0))?;
    // A removed person has no password, so a second removal would take them for one never joined.
    if removed {
        let detail = format!("{name} has already been removed");
        return Err(ServiceError::Conflict(detail));
    }
    if joined && !others_can_sign_in {
        let detail = format!("{name} is the only person who can sign in, so is not removed");
        return Err(ServiceError::Conflict(detail));
    }
    for sql in [
        "DELETE FROM sessions WHERE user_id = ?",
        "DELETE FROM codes WHERE user_id = ?",
        "DELETE FROM recovery_codes WHERE user_id = ?",
        "DELETE FROM passkeys WHERE user_id = ?",
        "DELETE FROM api_keys WHERE user_id = ?",
    ] {
        sqlx::query(sql).bind(person.0).execute(&mut *conn).await?;
    }
    sqlx::query("DELETE FROM join_links WHERE user_id = ?1 OR created_by = ?1")
        .bind(person.0)
        .execute(&mut *conn)
        .await?;
    let wrote: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM comments WHERE author_id = ?)")
            .bind(person.0)
            .fetch_one(&mut *conn)
            .await?;
    let sql = if joined || wrote {
        "UPDATE users SET password_hash = NULL, filter_buttons = NULL, \
         removed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ?"
    } else {
        "DELETE FROM users WHERE id = ?"
    };
    sqlx::query(sql).bind(person.0).execute(conn).await?;
    Ok(name)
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
