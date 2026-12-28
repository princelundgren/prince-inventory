//! Passkeys: where they work, and the challenges that wait for an answer. A challenge is kept in
//! memory and works once.

use std::collections::{HashMap, VecDeque};
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use prince_inventory_core::{
    NewPasskey, Passkey, PasskeyOptions, PasskeyRequest, PasskeySignIn, PasskeySignInOptions,
    validate_name,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use url::{Origin, Url};
use webauthn_rs::prelude::{
    PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential, RegisterPublicKeyCredential,
    WebauthnError,
};
use webauthn_rs::{Webauthn, WebauthnBuilder};

use super::changes::{changed, verify};
use super::{SignIn, SignInError};
use crate::host::passkey_host;
use crate::service::ServiceError;
use crate::token::{digest, new_token};

/// How long a challenge waits for its answer.
const CHALLENGE_FOR: Duration = Duration::from_secs(5 * 60);
/// The most challenges to sign in that wait at once, since anyone can ask for one.
const SIGN_INS_WAITING: usize = 4_096;
/// The one user every passkey is for, as the device's own list shows it.
const USER_NAME: &str = "admin";

/// What checks the passkeys of one host, at the origin the caller is at.
struct RelyingParty {
    host: String,
    origin: Origin,
    webauthn: Webauthn,
}

/// A passkey being added, not yet made by the device.
pub(super) struct Adding {
    relying_party: RelyingParty,
    state: PasskeyRegistration,
    name: String,
    expires: Instant,
}

/// A sign-in that has not been answered.
struct SigningIn {
    id: String,
    origin: Origin,
    webauthn: Webauthn,
    state: PasskeyAuthentication,
    expires: Instant,
}

#[derive(Default)]
pub(super) struct Challenges {
    /// By the digest of the session that asked.
    adding: HashMap<String, Adding>,
    /// The oldest first.
    signing_in: VecDeque<SigningIn>,
}

impl SignIn {
    fn challenges(&self) -> MutexGuard<'_, Challenges> {
        // Nothing can panic while the map is half changed.
        self.challenges
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The relying party at `origin`, an `Origin` header, if passkeys work there.
    fn relying_party(&self, origin: Option<&str>) -> Result<RelyingParty, SignInError> {
        let url = origin.and_then(|origin| Url::parse(origin).ok());
        let relying_party = url.and_then(|url| {
            let host = passkey_host(&self.public_urls, &url)?;
            let origin = url.origin();
            let builder = WebauthnBuilder::new(&host, &url).ok()?;
            let webauthn = builder.rp_name("PrinceInventory").build().ok()?;
            Some(RelyingParty {
                host,
                origin,
                webauthn,
            })
        });
        relying_party.ok_or(SignInError::NoPasskeysHere)
    }

    /// Whether one can sign in with a passkey at `host`, a `Host` header.
    pub(crate) async fn offers_passkeys(&self, host: &str) -> Result<bool, SignInError> {
        // Passkeys work over HTTPS wherever they work at all.
        let Ok(url) = Url::parse(&format!("https://{host}")) else {
            return Ok(false);
        };
        let Some(host) = passkey_host(&self.public_urls, &url) else {
            return Ok(false);
        };
        Ok(self.service.has_credentials(&host).await?)
    }

    /// What the browser at `origin` is asked to sign in with. Takes no turn, so that others
    /// guessing passwords do not stand in the way.
    pub(crate) async fn start_passkey_sign_in(
        &self,
        origin: Option<&str>,
    ) -> Result<PasskeySignInOptions, SignInError> {
        if !self.service.has_password().await? {
            return Err(SignInError::SetupRequired);
        }
        let relying_party = self.relying_party(origin)?;
        let stored = self.service.credentials(&relying_party.host).await?;
        if stored.is_empty() {
            return Err(SignInError::NoPasskeyForHost);
        }
        let webauthn = relying_party.webauthn;
        let (challenge, state) = webauthn
            .start_passkey_authentication(&stored)
            .map_err(failed)?;
        let options = object(&challenge.public_key)?;
        let id = new_token().map_err(ServiceError::from)?;
        let now = Instant::now();
        let waiting = SigningIn {
            id: id.clone(),
            origin: relying_party.origin,
            webauthn,
            state,
            expires: now + CHALLENGE_FOR,
        };
        let signing_in = &mut self.challenges().signing_in;
        while signing_in
            .front()
            .is_some_and(|waiting| now >= waiting.expires)
        {
            signing_in.pop_front();
        }
        if signing_in.len() >= SIGN_INS_WAITING {
            signing_in.pop_front();
        }
        signing_in.push_back(waiting);
        Ok(PasskeySignInOptions { id, options })
    }

    /// The token of a new session, if the answer to the challenge is a stored passkey's.
    pub(crate) async fn log_in_with_passkey(
        &self,
        origin: Option<&str>,
        answer: PasskeySignIn,
    ) -> Result<String, SignInError> {
        let waiting = {
            let signing_in = &mut self.challenges().signing_in;
            let at = signing_in
                .iter()
                .position(|waiting| waiting.id == answer.id);
            at.and_then(|at| signing_in.remove(at))
        };
        let waiting = waiting.filter(|waiting| {
            Instant::now() < waiting.expires && matches_origin(origin, &waiting.origin)
        });
        let waiting = waiting.ok_or(SignInError::PasskeyRefused)?;
        let signed: PublicKeyCredential = credential(answer.credential)?;
        // Not logged: a stranger could cause this at will, and the error quotes what was sent.
        let result = match waiting
            .webauthn
            .finish_passkey_authentication(&signed, &waiting.state)
        {
            Ok(result) => result,
            Err(error) => {
                // Only a right signature gets this far, so a stranger cannot fill the log with it.
                if matches!(error, WebauthnError::CredentialPossibleCompromise) {
                    // The warning matters more than the label, so a failed lookup does not stop it.
                    let passkey = self
                        .service
                        .passkey_label(signed.raw_id.as_ref())
                        .await
                        .ok()
                        .flatten();
                    let (id, name) = passkey.unzip();
                    tracing::warn!(
                        id,
                        name = name.as_deref().map(tracing::field::debug),
                        "passkey refused: its counter did not rise, so it may be copied"
                    );
                }
                return Err(SignInError::PasskeyRefused);
            }
        };
        let token = self.service.start_session_with_passkey(&result).await?;
        token.ok_or(SignInError::PasskeyRefused)
    }

    /// What the browser at `origin` is asked for a new passkey with.
    pub(crate) async fn start_passkey(
        &self,
        session: String,
        origin: Option<&str>,
        request: PasskeyRequest,
    ) -> Result<PasskeyOptions, SignInError> {
        let relying_party = self.relying_party(origin)?;
        let sign_in = self.clone();
        self.in_turn(async move {
            let service = &sign_in.service;
            verify(service, &session, &request.password).await?;
            let name = validate_name(&request.name).map_err(ServiceError::from)?;
            let code = request.code.as_deref();
            let enrollment = service.begin_passkey(&session, code, &name, &relying_party.host);
            let enrollment = enrollment.await?.map_err(changed)?;
            let present = enrollment.present.iter().map(|key| key.cred_id().clone());
            let (challenge, state) = relying_party
                .webauthn
                .start_passkey_registration(
                    enrollment.user_id,
                    USER_NAME,
                    USER_NAME,
                    Some(present.collect()),
                )
                .map_err(failed)?;
            let options = object(&challenge.public_key)?;
            let now = Instant::now();
            let adding = Adding {
                relying_party,
                state,
                name,
                expires: now + CHALLENGE_FOR,
            };
            let mut challenges = sign_in.challenges();
            challenges.adding.retain(|_, waiting| now < waiting.expires);
            challenges.adding.insert(digest(&session), adding);
            Ok(PasskeyOptions { options })
        })
        .await
    }

    /// Stores the passkey the browser made for the session's challenge.
    pub(crate) async fn add_passkey(
        &self,
        session: String,
        origin: Option<&str>,
        new: NewPasskey,
    ) -> Result<Passkey, SignInError> {
        let adding = self.challenges().adding.remove(&digest(&session));
        let adding = adding.filter(|adding| Instant::now() < adding.expires);
        let adding = adding.ok_or(SignInError::PasskeyNotStarted)?;
        if !matches_origin(origin, &adding.relying_party.origin) {
            return Err(SignInError::PasskeyRefused);
        }
        let made: RegisterPublicKeyCredential = credential(new.credential)?;
        let webauthn = &adding.relying_party.webauthn;
        // Not logged: the error quotes what was sent.
        let passkey = webauthn
            .finish_passkey_registration(&made, &adding.state)
            .map_err(|_| SignInError::PasskeyRefused)?;
        let host = &adding.relying_party.host;
        let added = self
            .service
            .add_passkey(&session, &adding.name, host, &passkey);
        added.await?.map_err(changed)
    }
}

fn matches_origin(origin: Option<&str>, expected: &Origin) -> bool {
    origin
        .and_then(|origin| Url::parse(origin).ok())
        .is_some_and(|url| &url.origin() == expected)
}

fn credential<T: DeserializeOwned>(sent: Map<String, Value>) -> Result<T, SignInError> {
    serde_json::from_value(Value::Object(sent)).map_err(|_| SignInError::PasskeyRefused)
}

fn object(options: &impl Serialize) -> Result<Map<String, Value>, SignInError> {
    let options = serde_json::to_value(options).and_then(serde_json::from_value);
    options.map_err(failed)
}

fn failed(error: impl std::error::Error + Send + Sync + 'static) -> SignInError {
    ServiceError::from(sqlx::Error::Encode(Box::new(error))).into()
}

#[cfg(test)]
mod tests {
    use webauthn_authenticator_rs::WebauthnAuthenticator as _;
    use webauthn_authenticator_rs::softpasskey::SoftPasskey;
    use webauthn_rs::prelude::Uuid;

    use super::*;
    use crate::db;
    use crate::service::Service;

    const PASSWORD: &str = "correct horse battery";

    /// A server with a password and a passkey of `localhost`, and the device that has it.
    async fn with_passkey(dir: &std::path::Path) -> (SignIn, SoftPasskey) {
        let url = format!("sqlite://{}", dir.join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool, dir).unwrap();
        service.set_first_password(PASSWORD).await.unwrap();
        let session = service.start_session().await.unwrap();
        let origin = Url::parse("http://localhost").unwrap();
        let webauthn = WebauthnBuilder::new("localhost", &origin).unwrap();
        let webauthn = webauthn.build().unwrap();
        let (options, state) = webauthn
            .start_passkey_registration(Uuid::new_v4(), USER_NAME, USER_NAME, None)
            .unwrap();
        let mut device = SoftPasskey::new(true);
        let made = device.do_registration(origin, options).unwrap();
        let passkey = webauthn.finish_passkey_registration(&made, &state);
        let passkey = passkey.unwrap();
        let added = service.add_passkey(&session, "phone", "localhost", &passkey);
        added.await.unwrap().unwrap();
        (SignIn::new(service, None, Default::default()), device)
    }

    // Guesses at the password hold the turn; a passkey must not wait for them.
    #[tokio::test]
    async fn signing_in_with_a_passkey_takes_no_turn() {
        let dir = tempfile::tempdir().unwrap();
        let (sign_in, _) = with_passkey(dir.path()).await;
        let _held = sign_in.turn.lock().await;
        let at_once = Duration::from_secs(2);

        let asked = sign_in.start_passkey_sign_in(Some("http://localhost"));
        let asked = tokio::time::timeout(at_once, asked).await;
        let answer = PasskeySignIn {
            id: asked.expect("no wait for a turn").unwrap().id,
            credential: Map::new(),
        };
        let answered = sign_in.log_in_with_passkey(Some("http://localhost"), answer);
        let answered = tokio::time::timeout(at_once, answered).await;

        let answered = answered.expect("no wait for a turn");
        assert!(matches!(answered, Err(SignInError::PasskeyRefused)));
    }

    #[tokio::test]
    async fn a_challenge_to_sign_in_waits_5_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let (sign_in, mut device) = with_passkey(dir.path()).await;
        let asked = Instant::now();
        let origin = Some("http://localhost");
        let challenge = sign_in.start_passkey_sign_in(origin).await.unwrap();
        {
            let mut challenges = sign_in.challenges();
            let waiting = challenges.signing_in.front_mut().unwrap();
            let waits = waiting.expires - asked;
            assert!(waits >= Duration::from_secs(300), "{waits:?}");
            assert!(waits < Duration::from_secs(310), "{waits:?}");
            waiting.expires = Instant::now();
        }
        // A right answer, which only its age speaks against.
        let options = serde_json::json!({ "publicKey": challenge.options });
        let origin = Url::parse("http://localhost").unwrap();
        let signed = device.do_authentication(origin, serde_json::from_value(options).unwrap());
        let signed = serde_json::to_value(signed.unwrap()).unwrap();
        let answer = PasskeySignIn {
            id: challenge.id,
            credential: serde_json::from_value(signed).unwrap(),
        };

        let late = sign_in
            .log_in_with_passkey(Some("http://localhost"), answer)
            .await;

        assert!(matches!(late, Err(SignInError::PasskeyRefused)), "{late:?}");
        assert!(sign_in.challenges().signing_in.is_empty());
    }

    #[tokio::test]
    async fn a_challenge_for_adding_waits_5_minutes() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("inventory.db").display());
        let pool = db::connect_sqlite(&url).await.unwrap();
        db::migrate(&pool).await.unwrap();
        let service = Service::open(pool, dir.path()).unwrap();
        service.set_first_password(PASSWORD).await.unwrap();
        let session = service.start_session().await.unwrap();
        let sign_in = SignIn::new(service, None, Default::default());
        let request = PasskeyRequest {
            name: "phone".to_owned(),
            password: PASSWORD.to_owned(),
            code: None,
        };
        let asked = Instant::now();
        let origin = Some("http://localhost");
        sign_in
            .start_passkey(session.clone(), origin, request)
            .await
            .unwrap();
        {
            let mut challenges = sign_in.challenges();
            let adding = challenges.adding.values_mut().next().unwrap();
            let waits = adding.expires - asked;
            assert!(waits >= Duration::from_secs(300), "{waits:?}");
            assert!(waits < Duration::from_secs(310), "{waits:?}");
            adding.expires = Instant::now();
        }
        let new = NewPasskey {
            credential: Map::new(),
        };

        let late = sign_in.add_passkey(session, origin, new).await;

        assert!(
            matches!(late, Err(SignInError::PasskeyNotStarted)),
            "{late:?}"
        );
    }

    #[tokio::test]
    async fn at_most_the_limit_of_sign_ins_wait_and_a_new_one_replaces_the_oldest() {
        let dir = tempfile::tempdir().unwrap();
        let (sign_in, mut device) = with_passkey(dir.path()).await;
        let origin = Some("http://localhost");
        let oldest = sign_in.start_passkey_sign_in(origin).await.unwrap();
        let second = sign_in.start_passkey_sign_in(origin).await.unwrap();
        {
            // Fill the queue up to the cap without making thousands of database calls.
            let mut challenges = sign_in.challenges();
            let template = challenges.signing_in.back().unwrap();
            let (origin, webauthn, state, expires) = (
                template.origin.clone(),
                template.webauthn.clone(),
                template.state.clone(),
                template.expires,
            );
            let filler = (2..SIGN_INS_WAITING).map(|i| SigningIn {
                id: format!("filler-{i}"),
                origin: origin.clone(),
                webauthn: webauthn.clone(),
                state: state.clone(),
                expires,
            });
            challenges.signing_in.extend(filler);
            assert_eq!(challenges.signing_in.len(), SIGN_INS_WAITING);
        }
        sign_in.start_passkey_sign_in(origin).await.unwrap();

        let mut sign = |challenge: PasskeySignInOptions| {
            let options = serde_json::json!({ "publicKey": challenge.options });
            let url = Url::parse("http://localhost").unwrap();
            let signed = device.do_authentication(url, serde_json::from_value(options).unwrap());
            let signed = serde_json::to_value(signed.unwrap()).unwrap();
            PasskeySignIn {
                id: challenge.id,
                credential: serde_json::from_value(signed).unwrap(),
            }
        };
        let replaced = sign_in.log_in_with_passkey(origin, sign(oldest)).await;
        assert!(
            matches!(replaced, Err(SignInError::PasskeyRefused)),
            "{replaced:?}"
        );
        let kept = sign_in.log_in_with_passkey(origin, sign(second)).await;
        assert!(kept.is_ok(), "{kept:?}");
    }

    #[tokio::test]
    async fn finishing_with_a_missing_or_different_origin_is_refused_and_uses_the_challenge() {
        let dir = tempfile::tempdir().unwrap();
        let (sign_in, mut device) = with_passkey(dir.path()).await;
        let origin = Some("http://localhost");
        let url = Url::parse("http://localhost").unwrap();
        let sign = |challenge: &PasskeySignInOptions, device: &mut SoftPasskey| {
            let options = serde_json::json!({ "publicKey": challenge.options });
            let signed =
                device.do_authentication(url.clone(), serde_json::from_value(options).unwrap());
            let signed = serde_json::to_value(signed.unwrap()).unwrap();
            PasskeySignIn {
                id: challenge.id.clone(),
                credential: serde_json::from_value(signed).unwrap(),
            }
        };

        for wrong in [None, Some("http://localhost:9999")] {
            let challenge = sign_in.start_passkey_sign_in(origin).await.unwrap();
            let answer = sign(&challenge, &mut device);
            let refused = sign_in
                .log_in_with_passkey(
                    wrong,
                    PasskeySignIn {
                        id: answer.id.clone(),
                        credential: answer.credential.clone(),
                    },
                )
                .await;
            assert!(
                matches!(refused, Err(SignInError::PasskeyRefused)),
                "{wrong:?}: {refused:?}"
            );
            let replayed = sign_in.log_in_with_passkey(origin, answer).await;
            assert!(
                matches!(replayed, Err(SignInError::PasskeyRefused)),
                "{wrong:?}: {replayed:?}"
            );
        }

        let session = sign_in.service.start_session().await.unwrap();
        for (i, wrong) in [None, Some("http://localhost:9999")]
            .into_iter()
            .enumerate()
        {
            let request = PasskeyRequest {
                name: format!("key-{i}"),
                password: PASSWORD.to_owned(),
                code: None,
            };
            let started = sign_in
                .start_passkey(session.clone(), origin, request)
                .await
                .unwrap();
            let options = serde_json::json!({ "publicKey": started.options });
            let mut fresh = SoftPasskey::new(true);
            let made = fresh.do_registration(url.clone(), serde_json::from_value(options).unwrap());
            let new = NewPasskey {
                credential: serde_json::from_value(serde_json::to_value(made.unwrap()).unwrap())
                    .unwrap(),
            };
            let refused = sign_in
                .add_passkey(
                    session.clone(),
                    wrong,
                    NewPasskey {
                        credential: new.credential.clone(),
                    },
                )
                .await;
            assert!(
                matches!(refused, Err(SignInError::PasskeyRefused)),
                "{wrong:?}: {refused:?}"
            );
            let replayed = sign_in.add_passkey(session.clone(), origin, new).await;
            assert!(
                matches!(replayed, Err(SignInError::PasskeyNotStarted)),
                "{wrong:?}: {replayed:?}"
            );
        }
    }
}
