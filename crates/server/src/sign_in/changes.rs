//! Changes to how to sign in, which take the password of the session's person again, and a code
//! while their codes are on, so that a browser left open, or a stolen session, cannot add a way in.

use std::time::{Duration, Instant};

use prince_inventory_core::{
    ApiKeyDraft, ApiKeyRequest, CodeSecret, CodesTurnedOn, Confirmation, JoinLink, NewApiKey,
    NewPerson, PasswordChange, PersonId, RecoveryCodes,
};

use super::{SignIn, SignInError};
use crate::service::{Refusal, Service, code_secret, new_secret, step_of};
use crate::token::digest;

/// How long a new secret waits for its first code.
const PENDING_FOR: Duration = Duration::from_secs(5 * 60);

/// A new secret of the authenticator app, not yet in use.
pub(super) struct PendingSecret {
    person: PersonId,
    secret: Vec<u8>,
    expires: Instant,
}

impl SignIn {
    /// A new secret for the authenticator app, which waits for a first code from this session.
    /// The codes in use, if any, stay.
    pub(crate) async fn start_codes(
        &self,
        session: String,
        confirmation: Confirmation,
    ) -> Result<CodeSecret, SignInError> {
        let sign_in = self.clone();
        self.in_turn(async move {
            let service = &sign_in.service;
            verify(service, &session, &confirmation.password).await?;
            let code = confirmation.code.as_deref();
            let spent = service.spend_code(&session, code).await?;
            spent.map_err(changed)?;
            let person = service.session_person(&session).await?;
            let person = person.ok_or(SignInError::SessionEnded)?;
            let secret = new_secret()?;
            let shown = code_secret(secret.clone(), &person.name)?;
            let now = Instant::now();
            let mut pending = sign_in.pending();
            pending.retain(|_, waiting| now < waiting.expires);
            let expires = now + PENDING_FOR;
            let waiting = PendingSecret {
                person: person.id,
                secret,
                expires,
            };
            pending.insert(digest(&session), waiting);
            Ok(shown)
        })
        .await
    }

    /// Turns codes on with the session's new secret, if `code` is from it. Returns the answer and
    /// the token of the new session.
    pub(crate) async fn turn_codes_on(
        &self,
        session: String,
        code: String,
    ) -> Result<(CodesTurnedOn, String), SignInError> {
        let sign_in = self.clone();
        self.in_turn(async move {
            let service = &sign_in.service;
            if !service.session_is_valid(&session).await? {
                return Err(SignInError::SessionEnded);
            }
            let key = digest(&session);
            let waiting = sign_in.pending().get(&key).and_then(|waiting| {
                (Instant::now() < waiting.expires).then(|| (waiting.person, waiting.secret.clone()))
            });
            let (person, secret) = waiting.ok_or(SignInError::CodesNotStarted)?;
            let step = step_of(&secret, &code)?.ok_or(SignInError::WrongFirstCode)?;
            let on = service.turn_codes_on(&session, &secret, step).await?;
            let on = on.map_err(changed)?;
            // Their every session has ended, so no other secret of theirs can be confirmed.
            sign_in
                .pending()
                .retain(|_, waiting| waiting.person != person);
            Ok(on)
        })
        .await
    }

    /// New recovery codes, which replace those left.
    pub(crate) async fn replace_recovery_codes(
        &self,
        session: String,
        confirmation: Confirmation,
    ) -> Result<RecoveryCodes, SignInError> {
        let service = self.service.clone();
        self.in_turn(async move {
            verify(&service, &session, &confirmation.password).await?;
            let code = confirmation.code.as_deref();
            let new = service.replace_recovery_codes(&session, code).await?;
            new.map_err(changed)
        })
        .await
    }

    pub(crate) async fn turn_codes_off(
        &self,
        session: String,
        confirmation: Confirmation,
    ) -> Result<(), SignInError> {
        let service = self.service.clone();
        self.in_turn(async move {
            verify(&service, &session, &confirmation.password).await?;
            let code = confirmation.code.as_deref();
            let off = service.turn_codes_off(&session, code).await?;
            off.map_err(changed)
        })
        .await
    }

    /// Replaces the password of the session's person and ends their every session; the answer is
    /// the token of a new one.
    pub(crate) async fn change_password(
        &self,
        session: String,
        change: PasswordChange,
    ) -> Result<String, SignInError> {
        let service = self.service.clone();
        self.in_turn(async move {
            let checked = verify(&service, &session, &change.password).await?;
            let code = change.code.as_deref();
            let done = service.change_password(&session, code, &checked, &change.new_password);
            done.await?.map_err(changed)
        })
        .await
    }

    /// Adds a person, who joins by the link this returns.
    pub(crate) async fn add_person(
        &self,
        session: String,
        request: NewPerson,
    ) -> Result<JoinLink, SignInError> {
        let service = self.service.clone();
        self.in_turn(async move {
            verify(&service, &session, &request.password).await?;
            let code = request.code.as_deref();
            let link = service.add_person(&session, code, &request.name);
            link.await?.map_err(changed)
        })
        .await
    }

    /// A new link for a person who has not joined, which ends their old one.
    pub(crate) async fn new_join_link(
        &self,
        session: String,
        person: PersonId,
        confirmation: Confirmation,
    ) -> Result<JoinLink, SignInError> {
        let service = self.service.clone();
        self.in_turn(async move {
            verify(&service, &session, &confirmation.password).await?;
            let code = confirmation.code.as_deref();
            let link = service.new_join_link(&session, code, person);
            link.await?.map_err(changed)
        })
        .await
    }

    /// Removes a person other than the session's own.
    pub(crate) async fn remove_person(
        &self,
        session: String,
        person: PersonId,
        confirmation: Confirmation,
    ) -> Result<(), SignInError> {
        let service = self.service.clone();
        self.in_turn(async move {
            verify(&service, &session, &confirmation.password).await?;
            let code = confirmation.code.as_deref();
            let removed = service.remove_person_for_session(&session, code, person);
            removed.await?.map_err(changed)
        })
        .await
    }

    /// A new API key, for the person of the session.
    pub(crate) async fn create_api_key(
        &self,
        session: String,
        request: ApiKeyRequest,
    ) -> Result<NewApiKey, SignInError> {
        let service = self.service.clone();
        self.in_turn(async move {
            verify(&service, &session, &request.password).await?;
            let draft = ApiKeyDraft {
                name: request.name,
                scope: request.scope,
            };
            let code = request.code.as_deref();
            let new = service.create_api_key_for_session(&session, code, &draft);
            new.await?.map_err(changed)
        })
        .await
    }
}

/// A change's refusal: what is gone is the session.
pub(super) fn changed(refusal: Refusal) -> SignInError {
    SignInError::refused(refusal, SignInError::SessionEnded)
}

/// Fails unless the session is still valid and `password` is its person's, and returns the stored
/// hash it matched. To be run in a turn: the session is asked for first, so that an ended one
/// learns nothing about the password.
pub(super) async fn verify(
    service: &Service,
    session: &str,
    password: &str,
) -> Result<String, SignInError> {
    let person = service.session_person(session).await?;
    let person = person.ok_or(SignInError::SessionEnded)?.id;
    let hash = service.verified_password_hash(person, password).await?;
    hash.ok_or(SignInError::WrongPassword)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    const PASSWORD: &str = "correct horse battery";

    #[tokio::test]
    async fn a_new_secret_waits_5_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool, dir.path()).unwrap();
        service.set_first_password(PASSWORD).await.unwrap();
        let session = service.start_session().await.unwrap();
        let sign_in = SignIn::new(service.clone(), None, Default::default());
        let confirmation = Confirmation {
            password: PASSWORD.to_owned(),
            code: None,
        };
        let asked = Instant::now();
        sign_in
            .start_codes(session.clone(), confirmation)
            .await
            .unwrap();
        {
            let mut pending = sign_in.pending();
            let secret = pending.values_mut().next().unwrap();
            let waits = secret.expires - asked;
            assert!(waits >= Duration::from_secs(300), "{waits:?}");
            assert!(waits < Duration::from_secs(310), "{waits:?}");
            secret.expires = Instant::now();
        }

        let late = sign_in.turn_codes_on(session, "000000".to_owned()).await;

        assert!(
            matches!(late, Err(SignInError::CodesNotStarted)),
            "{late:?}"
        );
        assert!(!service.codes_state(PersonId(1)).await.unwrap().on);
    }
}
