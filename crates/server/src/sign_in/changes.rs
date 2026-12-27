//! Changes to how to sign in, which take the admin password again, and a code while codes are on,
//! so that a browser left open, or a stolen session, cannot add a way in.

use prince_inventory_core::{ApiKeyDraft, ApiKeyRequest, NewApiKey};

use super::{SignIn, SignInError};
use crate::service::{Refusal, Service};

impl SignIn {
    /// A new API key, for the admin of the session.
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
fn changed(refusal: Refusal) -> SignInError {
    SignInError::refused(refusal, SignInError::SessionEnded)
}

/// Fails unless the session is still valid and `password` is the admin's. To be run in a turn:
/// the session is asked for first, so that an ended one learns nothing about the password.
async fn verify(service: &Service, session: &str, password: &str) -> Result<(), SignInError> {
    if !service.session_is_valid(session).await? {
        return Err(SignInError::SessionEnded);
    }
    let hash = service.verified_password_hash(password).await?;
    hash.map(drop).ok_or(SignInError::WrongPassword)
}
