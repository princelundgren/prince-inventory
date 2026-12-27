use std::fmt;

use serde::{Deserialize, Serialize};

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

/// What asking for a new API key takes: its name and scope, the admin password again and, while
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionState {
    pub state: SignInState,
}

/// What signing in takes: the password and, while codes are on, a code from the authenticator app
/// or a recovery code. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl fmt::Debug for LoginRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginRequest")
            .field("password", &"[REDACTED]")
            .field("code", &"[REDACTED]")
            .finish()
    }
}

/// What first-run setup takes: the token the server printed, and the password to set.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupRequest {
    pub token: String,
    pub password: String,
}

impl fmt::Debug for SetupRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SetupRequest")
            .field("token", &"[REDACTED]")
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
            password: secret.clone(),
            code: Some(secret.clone()),
        };
        let setup = SetupRequest {
            token: secret.clone(),
            password: secret.clone(),
        };

        let key = ApiKeyRequest {
            name: "tablet".to_owned(),
            scope: Scope::Read,
            password: secret.clone(),
            code: Some(secret.clone()),
        };

        let printed = format!("{login:?}{setup:?}{key:?}");

        assert!(!printed.contains(&secret), "{printed}");
    }

    #[test]
    fn requests_refuse_unknown_members() {
        let login = serde_json::from_str::<LoginRequest>;
        assert!(login(r#"{"password":"p"}"#).is_ok());
        assert!(login(r#"{"password":"p","extra":1}"#).is_err());
        let setup = serde_json::from_str::<SetupRequest>;
        assert!(setup(r#"{"token":"t","password":"p"}"#).is_ok());
        assert!(setup(r#"{"token":"t","password":"p","extra":1}"#).is_err());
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
}
