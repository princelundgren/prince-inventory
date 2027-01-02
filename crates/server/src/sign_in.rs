//! Signing in, first-run setup, joining and changes to how to sign in. Passwords, codes and setup
//! tokens are checked one at a time, a wrong one holds its turn for a second, and only a few can
//! be waiting. Joining takes its turn too, to hash the new password.

mod changes;
mod passkeys;

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::time::Duration;

use thiserror::Error;
use tokio::sync::{Mutex, Semaphore};

use crate::PublicUrl;
use crate::service::{FIRST_PERSON, Refusal, Service, ServiceError};
use crate::token::{digest, new_token};

const TURN_TIMEOUT: Duration = Duration::from_secs(5);
const WRONG_GUESS_WAIT: Duration = Duration::from_secs(1);
/// A wrong guess keeps its turn for a second, so no more than this many get one in [`TURN_TIMEOUT`].
const PLACES_IN_LINE: usize = 5;

/// Why a sign-in, the setup or a change to how to sign in was turned down.
#[derive(Debug, Error)]
pub enum SignInError {
    #[error("too many attempts are waiting; try again shortly")]
    Busy,
    #[error("the password is wrong")]
    WrongPassword,
    #[error("the setup token is wrong")]
    WrongSetupToken,
    #[error("this join link is wrong, used or expired; ask for a new one")]
    JoinLinkInvalid,
    #[error("no password is set yet; finish the first-run setup")]
    SetupRequired,
    #[error("a password is set already")]
    AlreadySetUp,
    #[error("the session has ended")]
    SessionEnded,
    #[error("a code is needed, from the authenticator app or a recovery code")]
    CodeRequired,
    #[error("the code is wrong or was used already")]
    WrongCode,
    #[error("the code is wrong or was used already")]
    WrongFirstCode,
    #[error(
        "too many wrong codes; sign in with a passkey or a recovery code, or reset the password on \
         the server"
    )]
    CodesLocked,
    #[error("no new secret is waiting for a code; start again")]
    CodesNotStarted,
    #[error("passkeys work only at localhost and at an https public URL")]
    NoPasskeysHere,
    #[error("no passkey was made at this address")]
    NoPasskeyForHost,
    #[error("no passkey is waiting to be added; start again")]
    PasskeyNotStarted,
    #[error("the passkey was refused")]
    PasskeyRefused,
    #[error(transparent)]
    Service(#[from] ServiceError),
}

/// A new token for [`SignIn::new`]: 32 random bytes in lowercase hex.
pub fn new_setup_token() -> Result<String, getrandom::Error> {
    new_token()
}

impl SignInError {
    /// The error for a refusal, where `stale` says what it means here that the caller's password
    /// or session is gone.
    fn refused(refusal: Refusal, stale: Self) -> Self {
        match refusal {
            Refusal::Stale => stale,
            Refusal::CodeRequired => Self::CodeRequired,
            Refusal::WrongCode => Self::WrongCode,
            Refusal::CodesLocked => Self::CodesLocked,
        }
    }
}

/// Signs in, sets up the first password and makes changes to how to sign in. Clones share one turn
/// and one line for it.
#[derive(Clone)]
pub struct SignIn {
    service: Service,
    setup_token_digest: Option<Arc<str>>,
    turn: Arc<Mutex<()>>,
    places: Arc<Semaphore>,
    /// New secrets of the authenticator app, by the digest of the session that asked.
    pending: Arc<std::sync::Mutex<HashMap<String, changes::PendingSecret>>>,
    /// The URLs whose hosts passkeys can work at.
    public_urls: Arc<[PublicUrl]>,
    challenges: Arc<std::sync::Mutex<passkeys::Challenges>>,
}

impl SignIn {
    /// Without a `setup_token`, setup is refused. Passkeys work at `localhost` and at the
    /// `https` URLs of `public_urls`.
    pub fn new(
        service: Service,
        setup_token: Option<String>,
        public_urls: Arc<[PublicUrl]>,
    ) -> Self {
        Self {
            service,
            setup_token_digest: setup_token.map(|token| digest(&token).into()),
            turn: Arc::default(),
            places: Arc::new(Semaphore::new(PLACES_IN_LINE)),
            pending: Arc::default(),
            public_urls,
            challenges: Arc::default(),
        }
    }

    /// The origin of the first public URL, which labels point at.
    pub fn public_url(&self) -> Option<String> {
        self.public_urls.first().map(PublicUrl::base)
    }

    fn pending(&self) -> MutexGuard<'_, HashMap<String, changes::PendingSecret>> {
        // Nothing can panic while the map is half changed.
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The token of a new session. `name` says who signs in once two or more people can, and is
    /// ignored until then.
    pub async fn log_in(
        &self,
        name: Option<String>,
        password: String,
        code: Option<String>,
    ) -> Result<String, SignInError> {
        if !self.service.has_password().await? {
            return Err(SignInError::SetupRequired);
        }
        let service = self.service.clone();
        self.in_turn(async move {
            let found = service.verify_sign_in(name.as_deref(), &password).await?;
            let (person, hash) = found.ok_or(SignInError::WrongPassword)?;
            // A reset or a removal since the check has ended every session, so it gets none.
            let session = service
                .start_session_for(person, &hash, code.as_deref())
                .await?;
            let session = session
                .map_err(|refusal| SignInError::refused(refusal, SignInError::WrongPassword))?;
            tracing::info!("signed in with the password");
            Ok(session)
        })
        .await
    }

    /// Makes the first person and returns the token of a new session.
    pub async fn set_up(
        &self,
        token: String,
        name: String,
        password: String,
    ) -> Result<String, SignInError> {
        if self.service.has_password().await? {
            return Err(SignInError::AlreadySetUp);
        }
        // Digests are compared, so the time taken says nothing about the token.
        let token_is_right = self.setup_token_digest.as_deref() == Some(digest(&token).as_str());
        let service = self.service.clone();
        self.in_turn(async move {
            // Another setup may have had the turn before this one.
            if service.has_password().await? {
                return Err(SignInError::AlreadySetUp);
            }
            if !token_is_right {
                return Err(SignInError::WrongSetupToken);
            }
            let hash = service.store_first_person(&name, &password).await?;
            let hash = hash.ok_or(SignInError::AlreadySetUp)?;
            // A reset since then has replaced this password, so its setter gets no session.
            let session = service.start_session_for(FIRST_PERSON, &hash, None).await?;
            let session = session.map_err(|_| SignInError::AlreadySetUp)?;
            tracing::info!("signed in by first-run setup");
            Ok(session)
        })
        .await
    }

    /// Whose join link `token` is. Takes no turn: a token is too long to be guessed.
    pub(crate) async fn join_name(&self, token: &str) -> Result<String, SignInError> {
        let name = self.service.joining_name(token).await?;
        name.ok_or(SignInError::JoinLinkInvalid)
    }

    /// Sets the password of the person `token` is for and returns the token of a new session,
    /// which replaces `old_session`.
    pub(crate) async fn join(
        &self,
        token: String,
        password: String,
        old_session: Option<String>,
    ) -> Result<String, SignInError> {
        // Asked first, so that a dead link takes no turn and nothing is hashed for it.
        self.join_name(&token).await?;
        let service = self.service.clone();
        self.in_turn(async move {
            let session = service.join(&token, &password, old_session.as_deref());
            session.await?.ok_or(SignInError::JoinLinkInvalid)
        })
        .await
    }

    async fn in_turn<T: Send + 'static>(
        &self,
        attempt: impl Future<Output = Result<T, SignInError>> + Send + 'static,
    ) -> Result<T, SignInError> {
        let turn = self.turn.clone();
        // Taken before spawning, or tasks would pile up for clients that have hung up.
        let place = self.places.clone().try_acquire_owned();
        let place = place.map_err(|_| SignInError::Busy)?;
        // Spawned before the wait, so a caller that hangs up cannot withdraw a queued guess.
        let task = tokio::spawn(async move {
            let _place = place;
            let _turn = tokio::time::timeout(TURN_TIMEOUT, turn.lock_owned())
                .await
                .map_err(|_| SignInError::Busy)?;
            let outcome = attempt.await;
            // Written only while the turn is held, so a stranger cannot fill the log with these.
            match &outcome {
                Err(SignInError::WrongPassword) => tracing::warn!("wrong password"),
                Err(SignInError::WrongSetupToken) => tracing::warn!("wrong setup token"),
                Err(SignInError::WrongCode) => {
                    tracing::warn!("wrong code, after the right password");
                }
                // The request had no password, so this is no sign that somebody knows it.
                Err(SignInError::WrongFirstCode) => {
                    tracing::warn!("wrong first code for a new secret");
                }
                Err(SignInError::CodesLocked) => {
                    tracing::warn!("codes are locked, and the password is known: reset it");
                }
                _ => return outcome,
            }
            tokio::time::sleep(WRONG_GUESS_WAIT).await;
            outcome
        });
        task.await
            .map_err(|error| ServiceError::from(io::Error::from(error)))?
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use sqlx::SqlitePool;
    use tokio::time::Instant;

    use super::{PLACES_IN_LINE, SignIn, SignInError};
    use crate::db;
    use crate::service::Service;

    // No database call is made: a paused clock would run past its time limits.
    #[tokio::test(start_paused = true)]
    async fn a_guess_waits_5_seconds_for_its_turn() {
        let dir = tempfile::tempdir().unwrap();
        let pool = SqlitePool::connect_lazy("sqlite::memory:").unwrap();
        let sign_in = SignIn::new(
            Service::open(pool, dir.path()).unwrap(),
            None,
            Arc::default(),
        );
        let _held = sign_in.turn.lock().await;
        let started = Instant::now();

        let refused = sign_in.in_turn(async { Ok(()) }).await;

        assert!(matches!(refused, Err(SignInError::Busy)));
        let waited = started.elapsed();
        let five_seconds = Duration::from_secs(5)..Duration::from_millis(5100);
        assert!(five_seconds.contains(&waited), "{waited:?}");
    }

    // Here, since only here can a test see that a guess has been taken in.
    #[tokio::test]
    async fn hanging_up_does_not_skip_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool, dir.path()).unwrap();
        let password = "correct horse battery";
        service.set_first_password(password).await.unwrap();
        let sign_in = SignIn::new(service, None, Arc::default());
        for taken in 1..=3 {
            let guessing = sign_in.clone();
            let guess = async move {
                guessing
                    .log_in(None, "incorrect horse".to_owned(), None)
                    .await
            };
            let guess = tokio::spawn(guess);
            let taken_in = async {
                while sign_in.places.available_permits() > PLACES_IN_LINE - taken {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            };
            tokio::time::timeout(Duration::from_secs(5), taken_in)
                .await
                .expect("a wrong guess should keep its place");
            guess.abort();
        }
        let started = Instant::now();

        sign_in
            .log_in(None, password.to_owned(), None)
            .await
            .unwrap();

        assert!(started.elapsed() >= Duration::from_millis(2500));
    }
}
