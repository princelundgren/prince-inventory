//! Codes from an authenticator app, and the recovery codes that stand in for them. Both are
//! checked and used up in the transaction of what they are asked for.

use prince_inventory_core::{CodeSecret, CodesState, CodesTurnedOn, PersonId, RecoveryCodes};
use sqlx::sqlite::SqliteConnection;
use sqlx::{Row, Sqlite, Transaction};
use totp_rs::{Builder, Secret, Totp};

use super::sessions::{insert_session_until, live_session};
use super::{Credential, Service, ServiceError, ServiceResult};
use crate::token::digest;

/// After this many wrong codes from the app in a row, it takes none.
const MAX_WRONG_CODES: i64 = 10;
const RECOVERY_CODES: usize = 10;

/// Why a sign-in, or a change to how to sign in, was turned down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// What let the caller get this far is gone: the password was replaced, or the session ended.
    Stale,
    CodeRequired,
    WrongCode,
    CodesLocked,
}

pub(crate) type Outcome<T> = ServiceResult<Result<T, Refusal>>;

/// A write transaction in which a code, if one was needed, was right and is used up.
pub(super) struct CodeUsed {
    pub(super) tx: Transaction<'static, Sqlite>,
    /// Whose session asked.
    pub(super) person: PersonId,
    was_recovery_code: bool,
}

impl CodeUsed {
    /// Commits what the code was asked for, and then logs a recovery code that went with it.
    pub(super) async fn commit(self) -> ServiceResult<()> {
        self.tx.commit().await?;
        if self.was_recovery_code {
            tracing::info!("recovery code used");
        }
        Ok(())
    }
}

/// What a code turned out to be.
enum Verdict {
    /// Right, or none is needed.
    Accepted,
    RecoveryCode,
    Refused(Refusal),
    /// The wrong code after which the app's are locked.
    LastWrongCode,
}

/// What a code is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    SignIn,
    Change,
}

impl Service {
    /// The write transaction of a change to how to sign in: the session is still valid and its
    /// person can sign in, and the code, while their codes are on, is used up.
    pub(super) async fn begin_change(
        &self,
        session_token: &str,
        code: Option<&str>,
    ) -> Outcome<CodeUsed> {
        let mut tx = self.begin_write().await?;
        let session = Credential::Session(session_token.to_owned());
        let Some(person) = session.person(&mut tx).await? else {
            return Ok(Err(Refusal::Stale));
        };
        use_code(tx, person, code, Purpose::Change, now()?).await
    }

    /// Whether `person`'s codes are on, and how many recovery codes they have left.
    pub async fn codes_state(&self, person: PersonId) -> ServiceResult<CodesState> {
        let row = sqlx::query(
            "SELECT EXISTS (SELECT 1 FROM codes WHERE user_id = ?1) AS is_on, \
             (SELECT COUNT(*) FROM recovery_codes WHERE user_id = ?1) AS recovery_codes_left",
        )
        .bind(person.0)
        .fetch_one(&self.pool)
        .await?;
        Ok(CodesState {
            on: row.try_get("is_on")?,
            recovery_codes_left: row.try_get("recovery_codes_left")?,
        })
    }

    /// Uses up the code of a change that writes nothing else.
    pub(crate) async fn spend_code(&self, session_token: &str, code: Option<&str>) -> Outcome<()> {
        match self.begin_change(session_token, code).await? {
            Ok(change) => {
                change.commit().await?;
                Ok(Ok(()))
            }
            Err(refusal) => Ok(Err(refusal)),
        }
    }

    /// Turns the codes of the session's person on with `secret`, whose code of `step` is thereby
    /// used. Their every session ends; the answer comes with the token of a new one that ends when
    /// the old one would have.
    pub(crate) async fn turn_codes_on(
        &self,
        session_token: &str,
        secret: &[u8],
        step: i64,
    ) -> Outcome<(CodesTurnedOn, String)> {
        let mut tx = self.begin_write().await?;
        let Some(session) = live_session(&mut *tx, session_token).await? else {
            return Ok(Err(Refusal::Stale));
        };
        let person = session.person.id;
        sqlx::query("DELETE FROM codes WHERE user_id = ?")
            .bind(person.0)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO codes (user_id, secret, last_step) VALUES (?, ?, ?)")
            .bind(person.0)
            .bind(secret)
            .bind(step)
            .execute(&mut *tx)
            .await?;
        let recovery_codes = new_recovery_codes(&mut tx, person).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = ?")
            .bind(person.0)
            .execute(&mut *tx)
            .await?;
        let token = insert_session_until(&mut tx, person, &session.expires_at).await?;
        let passkeys =
            sqlx::query_scalar("SELECT name FROM passkeys WHERE user_id = ? ORDER BY name")
                .bind(person.0)
                .fetch_all(&mut *tx)
                .await?;
        let api_keys =
            sqlx::query_scalar("SELECT name FROM api_keys WHERE user_id = ? ORDER BY name")
                .bind(person.0)
                .fetch_all(&mut *tx)
                .await?;
        tx.commit().await?;
        tracing::info!("codes turned on");
        let on = CodesTurnedOn {
            recovery_codes,
            passkeys,
            api_keys,
        };
        Ok(Ok((on, token)))
    }

    /// Fails with a conflict while codes are off.
    pub(crate) async fn replace_recovery_codes(
        &self,
        session_token: &str,
        code: Option<&str>,
    ) -> Outcome<RecoveryCodes> {
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let on = sqlx::query("SELECT 1 FROM codes WHERE user_id = ?")
            .bind(change.person.0)
            .fetch_optional(&mut *change.tx)
            .await?;
        if on.is_none() {
            return Err(ServiceError::Conflict("codes are off".to_owned()));
        }
        let recovery_codes = new_recovery_codes(&mut change.tx, change.person).await?;
        change.commit().await?;
        tracing::info!("recovery codes replaced");
        Ok(Ok(RecoveryCodes { recovery_codes }))
    }

    pub(crate) async fn turn_codes_off(
        &self,
        session_token: &str,
        code: Option<&str>,
    ) -> Outcome<()> {
        let mut change = match self.begin_change(session_token, code).await? {
            Ok(change) => change,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let removed = sqlx::query("DELETE FROM codes WHERE user_id = ?")
            .bind(change.person.0)
            .execute(&mut *change.tx)
            .await?;
        sqlx::query("DELETE FROM recovery_codes WHERE user_id = ?")
            .bind(change.person.0)
            .execute(&mut *change.tx)
            .await?;
        change.commit().await?;
        if removed.rows_affected() > 0 {
            tracing::info!("codes turned off");
        }
        Ok(Ok(()))
    }
}

/// A secret of 160 random bits, as RFC 4226 recommends.
pub(crate) fn new_secret() -> ServiceResult<Vec<u8>> {
    let mut secret = vec![0; 20];
    getrandom::fill(&mut secret)?;
    Ok(secret)
}

/// `secret` as an authenticator app takes it, for the account of `name`.
pub(crate) fn code_secret(secret: Vec<u8>, name: &str) -> ServiceResult<CodeSecret> {
    let base32 = Secret::from(secret.as_slice()).to_base32();
    // A colon would separate the issuer from the account in the address.
    let url = authenticator(secret, &name.replace(':', " "))?.to_url();
    let url = url.map_err(|error| sqlx::Error::Decode(error.to_string().into()))?;
    Ok(CodeSecret {
        secret: base32,
        url,
    })
}

/// The step whose code `code` is, if it is one of the app's for `secret` now.
pub(crate) fn step_of(secret: &[u8], code: &str) -> ServiceResult<Option<i64>> {
    let totp = authenticator(secret.to_vec(), "")?;
    let now = now()?;
    let step = normalized(code).and_then(|code| totp.check(&code, now));
    Ok(step.and_then(|step| i64::try_from(step).ok()))
}

/// Replaces `person`'s recovery codes, returning the new ones as they are shown.
async fn new_recovery_codes(
    conn: &mut SqliteConnection,
    person: PersonId,
) -> ServiceResult<Vec<String>> {
    sqlx::query("DELETE FROM recovery_codes WHERE user_id = ?")
        .bind(person.0)
        .execute(&mut *conn)
        .await?;
    let mut codes = Vec::with_capacity(RECOVERY_CODES);
    for _ in 0..RECOVERY_CODES {
        let mut bytes = [0; 10];
        getrandom::fill(&mut bytes)?;
        let code = Secret::from(bytes.as_slice()).to_base32();
        sqlx::query("INSERT INTO recovery_codes (code_hash, user_id) VALUES (?, ?)")
            .bind(digest(&code))
            .bind(person.0)
            .execute(&mut *conn)
            .await?;
        let groups = [&code[..4], &code[4..8], &code[8..12], &code[12..]];
        codes.push(groups.join("-"));
    }
    Ok(codes)
}

/// Seconds since 1970.
pub(super) fn now() -> ServiceResult<u64> {
    let since = std::time::UNIX_EPOCH.elapsed();
    Ok(since.map_err(std::io::Error::other)?.as_secs())
}

/// RFC 6238 as every authenticator app has it, which is the library's default: SHA-1, 6 digits,
/// 30 seconds, and one step either way. `account` is only shown, and may be empty where no address
/// is made.
fn authenticator(secret: Vec<u8>, account: &str) -> ServiceResult<Totp> {
    let totp = Builder::new()
        .with_secret(secret)
        .with_account_name(account)
        .with_issuer(Some("PrinceInventory"))
        .build();
    Ok(totp.map_err(|error| sqlx::Error::Decode(error.to_string().into()))?)
}

/// `code` without what does not matter in one, or `None` if nothing is left.
fn normalized(code: &str) -> Option<String> {
    let code: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    (!code.is_empty()).then(|| code.to_ascii_uppercase())
}

/// Checks and uses up `person`'s `code` in `tx`, unless their codes are off. A refusal is
/// committed here, so that a wrong code is counted; otherwise the code is used up only once the
/// caller commits.
pub(super) async fn use_code(
    mut tx: Transaction<'static, Sqlite>,
    person: PersonId,
    code: Option<&str>,
    purpose: Purpose,
    now: u64,
) -> Outcome<CodeUsed> {
    let (refusal, locks) = match check_code(&mut tx, person, code, purpose, now).await? {
        Verdict::Accepted => {
            return Ok(Ok(CodeUsed {
                tx,
                person,
                was_recovery_code: false,
            }));
        }
        Verdict::RecoveryCode => {
            return Ok(Ok(CodeUsed {
                tx,
                person,
                was_recovery_code: true,
            }));
        }
        Verdict::Refused(refusal) => (refusal, false),
        Verdict::LastWrongCode => (Refusal::WrongCode, true),
    };
    tx.commit().await?;
    if locks {
        tracing::warn!("codes locked after too many wrong codes");
    }
    Ok(Err(refusal))
}

async fn check_code(
    conn: &mut SqliteConnection,
    person: PersonId,
    code: Option<&str>,
    purpose: Purpose,
    now: u64,
) -> ServiceResult<Verdict> {
    let row = sqlx::query("SELECT secret, last_step, wrong_in_a_row FROM codes WHERE user_id = ?")
        .bind(person.0)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(row) = row else {
        return Ok(Verdict::Accepted);
    };
    let Some(code) = code.and_then(normalized) else {
        return Ok(Verdict::Refused(Refusal::CodeRequired));
    };
    let wrong_in_a_row = row.try_get::<i64, _>("wrong_in_a_row")?;
    let locked = wrong_in_a_row >= MAX_WRONG_CODES;
    // Only what could be a code of the app counts towards the limit.
    if code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit()) {
        if locked {
            return Ok(Verdict::Refused(Refusal::CodesLocked));
        }
        let step = authenticator(row.try_get("secret")?, "")?.check(&code, now);
        let Some(step) = step.and_then(|step| i64::try_from(step).ok()) else {
            sqlx::query("UPDATE codes SET wrong_in_a_row = wrong_in_a_row + 1 WHERE user_id = ?")
                .bind(person.0)
                .execute(conn)
                .await?;
            return Ok(if wrong_in_a_row + 1 == MAX_WRONG_CODES {
                Verdict::LastWrongCode
            } else {
                Verdict::Refused(Refusal::WrongCode)
            });
        };
        // Still in time but used already, most often by the admin: refused without being counted.
        if step <= row.try_get::<i64, _>("last_step")? {
            return Ok(Verdict::Refused(Refusal::WrongCode));
        }
        sqlx::query("UPDATE codes SET last_step = ?, wrong_in_a_row = 0 WHERE user_id = ?")
            .bind(step)
            .bind(person.0)
            .execute(conn)
            .await?;
    } else {
        let used = sqlx::query("DELETE FROM recovery_codes WHERE code_hash = ? AND user_id = ?")
            .bind(digest(&code))
            .bind(person.0)
            .execute(&mut *conn)
            .await?;
        if used.rows_affected() == 0 {
            return Ok(Verdict::Refused(Refusal::WrongCode));
        }
        // Signing in unlocks; a change from a session does not.
        if purpose == Purpose::SignIn || !locked {
            sqlx::query("UPDATE codes SET wrong_in_a_row = 0 WHERE user_id = ?")
                .bind(person.0)
                .execute(conn)
                .await?;
        }
        return Ok(Verdict::RecoveryCode);
    }
    Ok(Verdict::Accepted)
}

#[cfg(test)]
mod tests {
    use prince_inventory_core::{ApiKeyDraft, Scope};
    use sqlx::SqlitePool;
    use tempfile::TempDir;

    use super::*;
    use crate::db;
    use crate::service::reset_password;

    const SECRET: &[u8] = b"12345678901234567890";
    const PASSWORD: &str = "correct horse battery";
    const RECOVERY: &str = "ABCDEFGHIJKLMNOP";
    /// The first second of a step, so that the steps of the tests are whole ones.
    const THEN: u64 = 3_000_000_000;

    struct Fixture {
        service: Service,
        pool: SqlitePool,
        dir: TempDir,
    }

    /// A file database with the password [`PASSWORD`] and codes off.
    async fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        service.set_first_password(PASSWORD).await.unwrap();
        Fixture { service, pool, dir }
    }

    async fn turn_on(pool: &SqlitePool) {
        sqlx::query("INSERT INTO codes (user_id, secret, last_step) VALUES (1, ?, 0)")
            .bind(SECRET)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO recovery_codes (code_hash, user_id) VALUES (?, 1)")
            .bind(digest(RECOVERY))
            .execute(pool)
            .await
            .unwrap();
    }

    async fn codes_on() -> Fixture {
        let fixture = fixture().await;
        turn_on(&fixture.pool).await;
        fixture
    }

    /// The app's code at `time`.
    fn at(time: u64) -> String {
        let totp = authenticator(SECRET.to_vec(), "").unwrap();
        totp.generate(time).to_string()
    }

    fn wrong(time: u64) -> String {
        let right = [time - 30, time, time + 30].map(at);
        let mut codes = (0..).map(|code| format!("{code:06}"));
        codes.find(|code| !right.contains(code)).unwrap()
    }

    /// One use of a code, committed whatever its outcome.
    async fn give(
        pool: &SqlitePool,
        code: &str,
        purpose: Purpose,
        now: u64,
    ) -> Result<(), Refusal> {
        let tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let used = use_code(tx, PersonId(1), Some(code), purpose, now)
            .await
            .unwrap();
        match used {
            Ok(used) => {
                used.commit().await.unwrap();
                Ok(())
            }
            Err(refusal) => Err(refusal),
        }
    }

    async fn wrong_in_a_row(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT wrong_in_a_row FROM codes")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    async fn sessions(pool: &SqlitePool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[test]
    fn the_codes_are_those_of_rfc_6238() {
        // Appendix B, cut to 6 digits.
        assert_eq!(at(59), "287082");
        assert_eq!(at(1_111_111_109), "081804");
        assert_eq!(at(2_000_000_000), "279037");
    }

    #[tokio::test]
    async fn the_code_before_and_the_one_after_count_and_no_others() {
        for (steps, expected) in [
            (-2, Err(Refusal::WrongCode)),
            (-1, Ok(())),
            (0, Ok(())),
            (1, Ok(())),
            (2, Err(Refusal::WrongCode)),
        ] {
            let Fixture {
                pool, dir: _dir, ..
            } = codes_on().await;
            let code = at(THEN.saturating_add_signed(steps * 30));

            let outcome = give(&pool, &code, Purpose::SignIn, THEN).await;

            assert_eq!(outcome, expected, "{steps}");
        }
    }

    #[tokio::test]
    async fn a_code_works_once_and_no_earlier_one_after_it() {
        let Fixture {
            pool, dir: _dir, ..
        } = codes_on().await;
        let (before, now, after) = (at(THEN - 30), at(THEN), at(THEN + 30));
        assert_eq!(give(&pool, &now, Purpose::SignIn, THEN).await, Ok(()));

        for _ in 0..MAX_WRONG_CODES + 1 {
            for used in [&before, &now] {
                let outcome = give(&pool, used, Purpose::SignIn, THEN).await;
                assert_eq!(outcome, Err(Refusal::WrongCode));
            }
        }

        assert_eq!(wrong_in_a_row(&pool).await, 0);
        assert_eq!(give(&pool, &after, Purpose::SignIn, THEN).await, Ok(()));
    }

    #[tokio::test]
    async fn spaces_in_a_code_of_the_app_do_not_matter() {
        let Fixture {
            pool, dir: _dir, ..
        } = codes_on().await;
        let code = at(THEN);
        let spaced = format!(" {} {} ", &code[..3], &code[3..]);

        assert_eq!(give(&pool, &spaced, Purpose::SignIn, THEN).await, Ok(()));
    }

    #[tokio::test]
    async fn the_10th_wrong_code_in_a_row_locks_the_app_codes_for_good() {
        let Fixture { service, pool, dir } = codes_on().await;
        for _ in 0..MAX_WRONG_CODES - 1 {
            let outcome = give(&pool, &wrong(THEN), Purpose::SignIn, THEN).await;
            assert_eq!(outcome, Err(Refusal::WrongCode));
        }
        // A right one ends the row.
        assert_eq!(give(&pool, &at(THEN), Purpose::SignIn, THEN).await, Ok(()));
        for _ in 0..MAX_WRONG_CODES {
            let outcome = give(&pool, &wrong(THEN), Purpose::SignIn, THEN).await;
            assert_eq!(outcome, Err(Refusal::WrongCode));
        }

        // The count is stored, so a restart does not clear it.
        drop(service);
        let service = Service::open(pool.clone(), dir.path()).unwrap();
        let hash = service
            .verified_password_hash(PersonId(1), PASSWORD)
            .await
            .unwrap();
        let right = at(now().unwrap());
        let outcome = service
            .start_session_for(PersonId(1), &hash.unwrap(), Some(&right))
            .await
            .unwrap();

        assert_eq!(outcome, Err(Refusal::CodesLocked));
    }

    #[tokio::test]
    async fn a_recovery_code_works_once_however_it_is_typed() {
        let Fixture {
            pool, dir: _dir, ..
        } = codes_on().await;

        let typed = give(&pool, "abcd-EFGH ijkl-mnop ", Purpose::SignIn, THEN).await;
        let again = give(&pool, RECOVERY, Purpose::SignIn, THEN).await;

        assert_eq!(typed, Ok(()));
        assert_eq!(again, Err(Refusal::WrongCode));
    }

    #[tokio::test]
    async fn a_wrong_recovery_code_is_not_counted() {
        let Fixture {
            pool, dir: _dir, ..
        } = codes_on().await;

        for code in ["AAAAAAAAAAAAAAAA", "12345", "1234567", "12345a"] {
            let outcome = give(&pool, code, Purpose::SignIn, THEN).await;
            assert_eq!(outcome, Err(Refusal::WrongCode), "{code}");
        }

        assert_eq!(wrong_in_a_row(&pool).await, 0);
    }

    #[tokio::test]
    async fn only_signing_in_with_a_recovery_code_unlocks() {
        for (purpose, expected) in [
            (Purpose::Change, Err(Refusal::CodesLocked)),
            (Purpose::SignIn, Ok(())),
        ] {
            let Fixture {
                pool, dir: _dir, ..
            } = codes_on().await;
            for _ in 0..MAX_WRONG_CODES {
                let outcome = give(&pool, &wrong(THEN), Purpose::SignIn, THEN).await;
                assert_eq!(outcome, Err(Refusal::WrongCode));
            }

            assert_eq!(give(&pool, RECOVERY, purpose, THEN).await, Ok(()));

            assert_eq!(give(&pool, &at(THEN), purpose, THEN).await, expected);
        }
    }

    #[tokio::test]
    async fn a_recovery_code_used_for_a_change_ends_the_row_while_not_locked() {
        let Fixture {
            pool, dir: _dir, ..
        } = codes_on().await;
        for _ in 0..MAX_WRONG_CODES - 1 {
            let outcome = give(&pool, &wrong(THEN), Purpose::SignIn, THEN).await;
            assert_eq!(outcome, Err(Refusal::WrongCode));
        }

        assert_eq!(give(&pool, RECOVERY, Purpose::Change, THEN).await, Ok(()));

        let outcome = give(&pool, &wrong(THEN), Purpose::SignIn, THEN).await;
        assert_eq!(outcome, Err(Refusal::WrongCode));
        assert_eq!(give(&pool, &at(THEN), Purpose::SignIn, THEN).await, Ok(()));
    }

    #[tokio::test]
    async fn codes_turned_on_since_the_password_was_checked_are_asked_for() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = fixture().await;
        let hash = service
            .verified_password_hash(PersonId(1), PASSWORD)
            .await
            .unwrap();
        turn_on(&pool).await;

        let outcome = service
            .start_session_for(PersonId(1), &hash.unwrap(), None)
            .await;

        assert_eq!(outcome.unwrap(), Err(Refusal::CodeRequired));
        assert_eq!(sessions(&pool).await, 0);
    }

    #[tokio::test]
    async fn a_password_reset_since_it_was_checked_uses_up_no_code() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = codes_on().await;
        let hash = service
            .verified_password_hash(PersonId(1), PASSWORD)
            .await
            .unwrap();
        reset_password(&pool, None, "the new password")
            .await
            .unwrap();
        turn_on(&pool).await;

        let outcome = service
            .start_session_for(PersonId(1), &hash.unwrap(), Some(RECOVERY))
            .await;

        assert_eq!(outcome.unwrap(), Err(Refusal::Stale));
        assert_eq!(sessions(&pool).await, 0);
        assert_eq!(give(&pool, RECOVERY, Purpose::SignIn, THEN).await, Ok(()));
    }

    #[tokio::test]
    async fn of_two_sign_ins_with_one_code_at_once_one_gets_a_session() {
        let app_code = at(now().unwrap());
        for code in [app_code.as_str(), RECOVERY] {
            let Fixture {
                service,
                pool,
                dir: _dir,
            } = codes_on().await;
            let hash = service
                .verified_password_hash(PersonId(1), PASSWORD)
                .await
                .unwrap();
            let hash = hash.unwrap();

            let (one, other) = tokio::join!(
                service.start_session_for(PersonId(1), &hash, Some(code)),
                service.start_session_for(PersonId(1), &hash, Some(code)),
            );

            let outcomes = [one.unwrap(), other.unwrap()];
            assert_eq!(outcomes.iter().filter(|o| o.is_ok()).count(), 1, "{code}");
            assert_eq!(sessions(&pool).await, 1);
        }
    }

    fn draft() -> ApiKeyDraft {
        ApiKeyDraft {
            name: "intruder".to_owned(),
            scope: Scope::Manage,
        }
    }

    #[tokio::test]
    async fn an_ended_session_uses_up_no_code_and_counts_none() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = codes_on().await;
        let session = service.start_session().await.unwrap();
        service.end_session(&session).await.unwrap();

        for code in [RECOVERY, &wrong(now().unwrap())] {
            let created = service
                .create_api_key_for_session(&session, Some(code), &draft())
                .await;
            assert_eq!(created.unwrap().unwrap_err(), Refusal::Stale);
        }

        assert_eq!(wrong_in_a_row(&pool).await, 0);
        assert_eq!(give(&pool, RECOVERY, Purpose::SignIn, THEN).await, Ok(()));
    }

    #[tokio::test]
    async fn wrong_codes_of_changes_count_towards_the_same_limit() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = codes_on().await;
        let session = service.start_session().await.unwrap();
        for _ in 0..MAX_WRONG_CODES {
            let code = wrong(now().unwrap());
            let created = service
                .create_api_key_for_session(&session, Some(&code), &draft())
                .await;
            assert_eq!(created.unwrap().unwrap_err(), Refusal::WrongCode);
        }

        let right = at(now().unwrap());
        let created = service
            .create_api_key_for_session(&session, Some(&right), &draft())
            .await;

        assert_eq!(created.unwrap().unwrap_err(), Refusal::CodesLocked);
        assert_eq!(wrong_in_a_row(&pool).await, MAX_WRONG_CODES);
        assert!(service.list_api_keys().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_change_that_fails_uses_up_no_code() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = codes_on().await;
        service.create_api_key(&draft()).await.unwrap();
        let session = service.start_session().await.unwrap();

        let taken = service
            .create_api_key_for_session(&session, Some(RECOVERY), &draft())
            .await;

        assert!(taken.is_err());
        assert_eq!(give(&pool, RECOVERY, Purpose::SignIn, THEN).await, Ok(()));
    }

    #[tokio::test]
    async fn an_ended_session_turns_codes_neither_on_nor_off() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = codes_on().await;
        let session = service.start_session().await.unwrap();
        service.end_session(&session).await.unwrap();

        let on = service.turn_codes_on(&session, &[7; 20], 1).await.unwrap();
        let off = service.turn_codes_off(&session, Some(RECOVERY)).await;
        let new = service
            .replace_recovery_codes(&session, Some(RECOVERY))
            .await;

        assert_eq!(on.unwrap_err(), Refusal::Stale);
        assert_eq!(off.unwrap(), Err(Refusal::Stale));
        assert_eq!(new.unwrap().unwrap_err(), Refusal::Stale);
        let secret: Vec<u8> = sqlx::query_scalar("SELECT secret FROM codes")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(secret, SECRET);
        assert_eq!(give(&pool, RECOVERY, Purpose::SignIn, THEN).await, Ok(()));
    }

    #[tokio::test]
    async fn recovery_codes_are_stored_as_digests_only() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = fixture().await;
        let session = service.start_session().await.unwrap();

        let (on, _session) = service
            .turn_codes_on(&session, &[7; 20], 1)
            .await
            .unwrap()
            .unwrap();

        let mut stored: Vec<String> = sqlx::query_scalar("SELECT code_hash FROM recovery_codes")
            .fetch_all(&pool)
            .await
            .unwrap();
        let shown = on.recovery_codes.iter();
        let mut expected: Vec<String> = shown.map(|code| digest(&code.replace('-', ""))).collect();
        stored.sort_unstable();
        expected.sort_unstable();
        assert_eq!(stored, expected);
    }

    #[tokio::test]
    async fn a_new_secret_starts_the_count_again() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = codes_on().await;
        for _ in 0..MAX_WRONG_CODES {
            let outcome = give(&pool, &wrong(THEN), Purpose::SignIn, THEN).await;
            assert_eq!(outcome, Err(Refusal::WrongCode));
        }
        let session = service.start_session().await.unwrap();

        let on = service.turn_codes_on(&session, SECRET, 1).await.unwrap();

        assert!(on.is_ok());
        assert_eq!(wrong_in_a_row(&pool).await, 0);
    }

    #[tokio::test]
    async fn turning_codes_on_keeps_the_sessions_expiry() {
        let Fixture {
            service,
            pool,
            dir: _dir,
        } = fixture().await;
        let session = service.start_session().await.unwrap();
        let expected: String = sqlx::query_scalar(
            "UPDATE sessions SET expires_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 day') \
             WHERE token_hash = ? RETURNING expires_at",
        )
        .bind(digest(&session))
        .fetch_one(&pool)
        .await
        .unwrap();

        let (_, replacement) = service
            .turn_codes_on(&session, SECRET, 1)
            .await
            .unwrap()
            .unwrap();

        let actual: String =
            sqlx::query_scalar("SELECT expires_at FROM sessions WHERE token_hash = ?")
                .bind(digest(&replacement))
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(actual, expected);
    }
}
