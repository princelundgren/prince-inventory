//! Passkeys: where they work, and the challenges that wait for an answer. A challenge is kept in
//! memory and works once.

use std::collections::HashMap;
use std::sync::{MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use prince_inventory_core::{NewPasskey, Passkey, PasskeyOptions, PasskeyRequest, validate_name};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use url::Url;
use webauthn_rs::prelude::{PasskeyRegistration, RegisterPublicKeyCredential};
use webauthn_rs::{Webauthn, WebauthnBuilder};

use super::changes::{changed, verify};
use super::{SignIn, SignInError};
use crate::host::passkey_host;
use crate::service::ServiceError;
use crate::token::digest;

/// How long a challenge waits for its answer.
const CHALLENGE_FOR: Duration = Duration::from_secs(5 * 60);
/// The one user every passkey is for, as the device's own list shows it.
const USER_NAME: &str = "admin";

/// What checks the passkeys of one host, at the origin the caller is at.
struct RelyingParty {
    host: String,
    webauthn: Webauthn,
}

/// A passkey being added, not yet made by the device.
pub(super) struct Adding {
    relying_party: RelyingParty,
    state: PasskeyRegistration,
    name: String,
    expires: Instant,
}

/// By the digest of the session that asked.
pub(super) type Challenges = HashMap<String, Adding>;

impl SignIn {
    fn challenges(&self) -> MutexGuard<'_, Challenges> {
        // Nothing can panic while the map is half changed.
        self.challenges
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The relying party at `origin`, an `Origin` header, if passkeys work there.
    fn relying_party(&self, origin: Option<&str>) -> Result<RelyingParty, SignInError> {
        let origin = origin.and_then(|origin| Url::parse(origin).ok());
        let relying_party = origin.and_then(|origin| {
            let host = passkey_host(&self.public_urls, &origin)?;
            let builder = WebauthnBuilder::new(&host, &origin).ok()?;
            let webauthn = builder.rp_name("PrinceInventory").build().ok()?;
            Some(RelyingParty { host, webauthn })
        });
        relying_party.ok_or(SignInError::NoPasskeysHere)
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
            challenges.retain(|_, waiting| now < waiting.expires);
            challenges.insert(digest(&session), adding);
            Ok(PasskeyOptions { options })
        })
        .await
    }

    /// Stores the passkey the browser made for the session's challenge.
    pub(crate) async fn add_passkey(
        &self,
        session: String,
        new: NewPasskey,
    ) -> Result<Passkey, SignInError> {
        let adding = self.challenges().remove(&digest(&session));
        let adding = adding.filter(|adding| Instant::now() < adding.expires);
        let adding = adding.ok_or(SignInError::PasskeyNotStarted)?;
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
    use super::*;
    use crate::db;
    use crate::service::Service;

    const PASSWORD: &str = "correct horse battery";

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
            let adding = challenges.values_mut().next().unwrap();
            let waits = adding.expires - asked;
            assert!(waits >= Duration::from_secs(300), "{waits:?}");
            assert!(waits < Duration::from_secs(310), "{waits:?}");
            adding.expires = Instant::now();
        }
        let new = NewPasskey {
            credential: Map::new(),
        };

        let late = sign_in.add_passkey(session, new).await;

        assert!(
            matches!(late, Err(SignInError::PasskeyNotStarted)),
            "{late:?}"
        );
    }
}
