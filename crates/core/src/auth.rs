use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What an API key may do. Each scope includes the ones before it.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Read,
    Write,
    Manage,
}

impl Scope {
    /// The stored and serialized name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Manage => "manage",
        }
    }
}

/// Identifies an API key; never reused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ApiKeyId(pub i64);

/// Identifies a person; never reused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonId(pub i64);

/// Someone who signs in.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub name: String,
}

/// A person who is not removed, as the others see them.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonSummary {
    pub id: PersonId,
    pub name: String,
    /// Whether they have a password.
    pub joined: bool,
}

/// What adding a person takes: their name, your password again and, while your codes are on, a
/// code from the authenticator app or a recovery code. Read from JSON, an unknown member is
/// refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPerson {
    pub name: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl fmt::Debug for NewPerson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewPerson")
            .field("name", &self.name)
            .field("password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// The link a person joins by, whose token is in this answer only.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinLink {
    pub person: Person,
    /// Works once, at `<origin>/join#<token>`.
    pub token: String,
    /// UTC RFC 3339.
    pub expires_at: String,
}

impl fmt::Debug for JoinLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinLink")
            .field("person", &self.person)
            .field("token", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// The token of a join link, to ask whose it is. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinToken {
    pub token: String,
}

impl fmt::Debug for JoinToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinToken")
            .field("token", &"[REDACTED]")
            .finish()
    }
}

/// Whose join link it is.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinName {
    pub name: String,
}

/// What joining takes: the token of the link and the password to sign in with. Read from JSON,
/// an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinRequest {
    pub token: String,
    pub password: String,
}

impl fmt::Debug for JoinRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JoinRequest")
            .field("token", &"[REDACTED]")
            .field("password", &"[REDACTED]")
            .finish()
    }
}

/// What is known about an API key, its token aside. The timestamp is UTC RFC 3339.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiKey {
    pub id: ApiKeyId,
    pub name: String,
    pub scope: Scope,
    pub created_at: String,
}

/// What a new API key is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyDraft {
    pub name: String,
    pub scope: Scope,
}

/// What asking for a new API key takes: its name and scope, the password again and, while
/// codes are on, a code from the authenticator app or a recovery code.
/// Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiKeyRequest {
    pub name: String,
    pub scope: Scope,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl fmt::Debug for ApiKeyRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiKeyRequest")
            .field("name", &self.name)
            .field("scope", &self.scope)
            .field("password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// A key just created, with the token that is shown this once.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewApiKey {
    pub key: ApiKey,
    pub token: String,
}

impl fmt::Debug for NewApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewApiKey")
            .field("key", &self.key)
            .field("token", &"[REDACTED]")
            .finish()
    }
}

/// Where signing in stands for the caller.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInState {
    /// No password is set yet.
    SetupRequired,
    SignedOut,
    /// The request carries a valid session; an API key does not count.
    SignedIn,
}

/// The answer to reading the session.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    pub state: SignInState,
    /// Whether one can sign in with a passkey at the `Host` asked.
    pub passkeys: bool,
    /// Whether signing in with a password takes a name: two or more people have one.
    pub name_needed: bool,
    /// Who is signed in; null unless the state is `signed_in`.
    pub person: Option<Person>,
    /// The scheme, host and port of the first of the server's public URLs; null unless the state
    /// is `signed_in` and the server has one.
    pub public_url: Option<String>,
}

/// What a change to how to sign in takes: the password again and, while codes are on, a
/// code from the authenticator app or a recovery code. Read from JSON, an unknown member is
/// refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl fmt::Debug for Confirmation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Confirmation")
            .field("password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// What changing your password takes: the current one, the new one and, while codes are on, a
/// code from the authenticator app or a recovery code. Read from JSON, an unknown member is
/// refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasswordChange {
    pub password: String,
    pub new_password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl fmt::Debug for PasswordChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasswordChange")
            .field("password", &"[REDACTED]")
            .field("new_password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// A person's new name. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonName {
    pub name: String,
}

/// A new secret for an authenticator app, not yet in use.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeSecret {
    /// In base32, to type into the app.
    pub secret: String,
    /// The `otpauth` address of the secret, to show as a QR code.
    pub url: String,
}

impl fmt::Debug for CodeSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodeSecret")
            .field("secret", &"[REDACTED]")
            .field("url", &"[REDACTED]")
            .finish()
    }
}

/// The code that turns codes on, from the app that was given the new secret. Read from JSON, an
/// unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstCode {
    pub code: String,
}

impl fmt::Debug for FirstCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FirstCode")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// The answer to turning codes on; the recovery codes are in this answer only.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodesTurnedOn {
    pub recovery_codes: Vec<String>,
    /// The names of the passkeys that still work.
    pub passkeys: Vec<String>,
    /// The names of the API keys that still work.
    pub api_keys: Vec<String>,
}

impl fmt::Debug for CodesTurnedOn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CodesTurnedOn")
            .field("recovery_codes", &"[REDACTED]")
            .field("passkeys", &self.passkeys)
            .field("api_keys", &self.api_keys)
            .finish()
    }
}

/// Identifies a passkey; never reused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PasskeyId(pub i64);

/// What is known about a passkey. The timestamps are UTC RFC 3339.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passkey {
    pub id: PasskeyId,
    pub name: String,
    /// The host name the passkey was made at, the only one it works at.
    pub host: String,
    pub created_at: String,
    /// Null until it has signed in.
    pub last_used_at: Option<String>,
}

/// What adding a passkey starts with: its name, the password again and, while codes are
/// on, a code from the authenticator app or a recovery code. Read from JSON, an unknown member is
/// refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasskeyRequest {
    pub name: String,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl fmt::Debug for PasskeyRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasskeyRequest")
            .field("name", &self.name)
            .field("password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// The options the browser makes a new passkey from.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeyOptions {
    /// For `PublicKeyCredential.parseCreationOptionsFromJSON`.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub options: Map<String, Value>,
}

impl fmt::Debug for PasskeyOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasskeyOptions")
            .field("options", &"[REDACTED]")
            .finish()
    }
}

/// The new passkey the browser made. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPasskey {
    /// The `toJSON()` of the credential.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub credential: Map<String, Value>,
}

impl fmt::Debug for NewPasskey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewPasskey")
            .field("credential", &"[REDACTED]")
            .finish()
    }
}

/// The challenge the browser signs with a passkey, and its options.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeySignInOptions {
    /// Names this challenge in the answer, for one use within 5 minutes.
    pub id: String,
    /// For `PublicKeyCredential.parseRequestOptionsFromJSON`.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub options: Map<String, Value>,
}

impl fmt::Debug for PasskeySignInOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasskeySignInOptions")
            .field("id", &"[REDACTED]")
            .field("options", &"[REDACTED]")
            .finish()
    }
}

/// What signing in with a passkey takes. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PasskeySignIn {
    /// The `id` of the challenge.
    pub id: String,
    /// The `toJSON()` of the credential.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub credential: Map<String, Value>,
}

impl fmt::Debug for PasskeySignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasskeySignIn")
            .field("id", &"[REDACTED]")
            .field("credential", &"[REDACTED]")
            .finish()
    }
}

/// New recovery codes, which are in this answer only.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryCodes {
    pub recovery_codes: Vec<String>,
}

impl fmt::Debug for RecoveryCodes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecoveryCodes")
            .field("recovery_codes", &"[REDACTED]")
            .finish()
    }
}

/// Whether codes are on, and how many recovery codes are left.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodesState {
    pub on: bool,
    pub recovery_codes_left: u32,
}

/// What signing in takes: the password, the name where one is needed (else it is ignored) and,
/// while codes are on, a code from the authenticator app or a recovery code. Read from JSON, an
/// unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginRequest")
            .field("name", &self.name)
            .field("password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// What first-run setup takes: the token the server printed, and the first person's name and
/// password.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupRequest {
    pub token: String,
    pub name: String,
    pub password: String,
}

impl fmt::Debug for SetupRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetupRequest")
            .field("token", &"[REDACTED]")
            .field("name", &self.name)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_do_not_print_their_secrets() {
        let secret = "correct horse battery".to_owned();
        let login = LoginRequest {
            name: Some("Ann".to_owned()),
            password: secret.clone(),
            code: Some(secret.clone()),
        };
        let setup = SetupRequest {
            token: secret.clone(),
            name: "Ann".to_owned(),
            password: secret.clone(),
        };

        let key = ApiKeyRequest {
            name: "tablet".to_owned(),
            scope: Scope::Read,
            password: secret.clone(),
            code: Some(secret.clone()),
        };

        let change = PasswordChange {
            password: secret.clone(),
            new_password: secret.clone(),
            code: Some(secret.clone()),
        };

        let printed = format!("{login:?}{setup:?}{key:?}{change:?}");

        assert!(!printed.contains(&secret), "{printed}");
    }

    #[test]
    fn debug_output_omits_the_secrets_of_people() {
        let secret = "hunter2".to_owned();
        let person = Person {
            id: PersonId(2),
            name: "Bo".to_owned(),
        };

        let printed = format!(
            "{:?}{:?}",
            NewPerson {
                name: "Bo".to_owned(),
                password: secret.clone(),
                code: Some(secret.clone()),
            },
            JoinLink {
                person,
                token: secret.clone(),
                expires_at: "2030-01-01T00:00:00.000Z".to_owned(),
            },
        ) + &format!(
            "{:?}{:?}",
            JoinToken {
                token: secret.clone(),
            },
            JoinRequest {
                token: secret.clone(),
                password: secret.clone(),
            },
        );

        assert!(!printed.contains(&secret), "{printed}");
    }

    #[test]
    fn requests_refuse_unknown_members() {
        let login = serde_json::from_str::<LoginRequest>;
        assert!(login(r#"{"password":"p"}"#).is_ok());
        assert!(login(r#"{"password":"p","extra":1}"#).is_err());
        let setup = serde_json::from_str::<SetupRequest>;
        assert!(setup(r#"{"token":"t","name":"Ann","password":"p"}"#).is_ok());
        assert!(setup(r#"{"token":"t","name":"Ann","password":"p","extra":1}"#).is_err());
        let change = serde_json::from_str::<PasswordChange>;
        assert!(change(r#"{"password":"p","new_password":"n"}"#).is_ok());
        assert!(change(r#"{"password":"p","new_password":"n","extra":1}"#).is_err());
        let new = serde_json::from_str::<NewPerson>;
        assert!(new(r#"{"name":"Bo","password":"p"}"#).is_ok());
        assert!(new(r#"{"name":"Bo","password":"p","extra":1}"#).is_err());
        let token = serde_json::from_str::<JoinToken>;
        assert!(token(r#"{"token":"t"}"#).is_ok());
        assert!(token(r#"{"token":"t","extra":1}"#).is_err());
        let join = serde_json::from_str::<JoinRequest>;
        assert!(join(r#"{"token":"t","password":"p"}"#).is_ok());
        assert!(join(r#"{"token":"t","password":"p","extra":1}"#).is_err());
        let name = serde_json::from_str::<PersonName>;
        assert!(name(r#"{"name":"Ann"}"#).is_ok());
        assert!(name(r#"{"name":"Ann","extra":1}"#).is_err());
    }

    #[test]
    fn keys_have_the_documented_json_form() {
        let request = ApiKeyRequest {
            name: "tablet".to_owned(),
            scope: Scope::Read,
            password: "p".to_owned(),
            code: None,
        };

        assert_eq!(serde_json::to_string(&ApiKeyId(7)).unwrap(), "7");
        for scope in [Scope::Read, Scope::Write, Scope::Manage] {
            assert_eq!(serde_json::to_value(scope).unwrap(), scope.as_str());
        }
        let read = serde_json::from_str::<ApiKeyRequest>;
        let body = r#"{"name":"tablet","scope":"read","password":"p"}"#;
        assert_eq!(read(body).unwrap(), request);
        assert!(read(r#"{"name":"tablet","scope":"read"}"#).is_err());
        let extra = r#"{"name":"tablet","scope":"read","password":"p","extra":1}"#;
        assert!(read(extra).is_err());
    }

    #[test]
    fn debug_output_omits_the_secrets_of_codes() {
        let secret = "hunter2".to_owned();

        let printed = format!(
            "{:?}{:?}{:?}{:?}{:?}",
            Confirmation {
                password: secret.clone(),
                code: Some(secret.clone()),
            },
            CodeSecret {
                secret: secret.clone(),
                url: secret.clone(),
            },
            FirstCode {
                code: secret.clone(),
            },
            CodesTurnedOn {
                recovery_codes: vec![secret.clone()],
                passkeys: Vec::new(),
                api_keys: Vec::new(),
            },
            RecoveryCodes {
                recovery_codes: vec![secret.clone()],
            },
        );

        assert!(!printed.contains(&secret), "{printed}");
    }

    #[test]
    fn debug_output_omits_the_secrets_of_passkeys() {
        let secret = "hunter2".to_owned();
        let map = Map::from_iter([("k".to_owned(), Value::from(secret.clone()))]);
        let printed = format!(
            "{:?}{:?}{:?}",
            PasskeyRequest {
                name: "phone".to_owned(),
                password: secret.clone(),
                code: Some(secret.clone()),
            },
            PasskeyOptions {
                options: map.clone(),
            },
            NewPasskey { credential: map },
        );

        assert!(!printed.contains(&secret), "{printed}");
    }

    #[test]
    fn debug_output_omits_the_secrets_of_passkey_sign_in() {
        let secret = "hunter2".to_owned();
        let map = Map::from_iter([("k".to_owned(), Value::from(secret.clone()))]);
        let printed = format!(
            "{:?}{:?}",
            PasskeySignInOptions {
                id: secret.clone(),
                options: map.clone(),
            },
            PasskeySignIn {
                id: secret.clone(),
                credential: map,
            },
        );

        assert!(!printed.contains(&secret), "{printed}");
    }
}
