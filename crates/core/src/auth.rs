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

/// What a new API key is made from. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiKeyDraft {
    pub name: String,
    pub scope: Scope,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_documented_json_form() {
        let draft = ApiKeyDraft {
            name: "tablet".to_owned(),
            scope: Scope::Read,
        };

        assert_eq!(serde_json::to_string(&ApiKeyId(7)).unwrap(), "7");
        for scope in [Scope::Read, Scope::Write, Scope::Manage] {
            assert_eq!(serde_json::to_value(scope).unwrap(), scope.as_str());
        }
        let read = serde_json::from_str::<ApiKeyDraft>;
        assert_eq!(read(r#"{"name":"tablet","scope":"read"}"#).unwrap(), draft);
        assert!(read(r#"{"name":"tablet","scope":"read","extra":1}"#).is_err());
    }
}
