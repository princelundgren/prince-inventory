use serde::{Deserialize, Serialize};

use crate::{EntityType, ItemId, LocationId, MAX_COMMENT_LEN, PersonId, ValidationError};

/// Identifies a comment; never reused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommentId(pub i64);

/// The record a comment belongs to.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entity_type", content = "entity_id", rename_all = "snake_case")]
pub enum CommentTarget {
    Item(ItemId),
    Location(LocationId),
}

impl CommentTarget {
    pub fn new(entity_type: EntityType, id: i64) -> Self {
        match entity_type {
            EntityType::Item => Self::Item(ItemId(id)),
            EntityType::Location => Self::Location(LocationId(id)),
        }
    }

    pub fn entity_type(self) -> EntityType {
        match self {
            Self::Item(_) => EntityType::Item,
            Self::Location(_) => EntityType::Location,
        }
    }

    pub fn entity_id(self) -> i64 {
        match self {
            Self::Item(id) => id.0,
            Self::Location(id) => id.0,
        }
    }
}

/// Who wrote a comment.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentAuthor {
    pub id: PersonId,
    pub name: String,
    /// Whether the person has since been removed.
    pub removed: bool,
}

/// A timestamped note on an item or a location. Timestamps are UTC RFC 3339.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: CommentId,
    #[serde(flatten)]
    pub target: CommentTarget,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    /// Who wrote it, kept through edits; null if that is not known.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub author: Option<CommentAuthor>,
}

/// The body of a new comment or an edit to one.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommentDraft {
    pub body: String,
}

/// Trims surrounding whitespace and fails if the body is empty or longer than
/// [`MAX_COMMENT_LEN`] characters.
pub fn validate_comment(raw: &str) -> Result<String, ValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ValidationError::EmptyComment);
    }
    let actual = trimmed.chars().count();
    if actual > MAX_COMMENT_LEN {
        return Err(ValidationError::CommentTooLong {
            max: MAX_COMMENT_LEN,
            actual,
        });
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn comment_names_its_target_beside_its_other_fields() {
        let json = json!({
            "id": 1,
            "entity_type": "item",
            "entity_id": 7,
            "body": "Replaced chuck",
            "created_at": "2026-01-01T00:00:00.000Z",
            "updated_at": "2026-01-01T00:00:00.000Z",
            "author": {"id": 1, "name": "Ann", "removed": false},
        });

        let comment: Comment = serde_json::from_value(json.clone()).unwrap();

        assert_eq!(comment.target, CommentTarget::Item(ItemId(7)));
        assert_eq!(serde_json::to_value(&comment).unwrap(), json);
    }

    #[test]
    fn comment_draft_refuses_unknown_members() {
        let draft: CommentDraft = serde_json::from_value(json!({"body": "Note"})).unwrap();
        assert_eq!(draft.body, "Note");
        assert!(serde_json::from_value::<CommentDraft>(json!({})).is_err());
        assert!(
            serde_json::from_value::<CommentDraft>(json!({"body": "Note", "extra": 1})).is_err()
        );
    }

    #[test]
    fn validate_comment_trims_and_enforces_bounds() {
        assert_eq!(
            validate_comment("  Line 1\n  Line 2  ").unwrap(),
            "Line 1\n  Line 2"
        );
        assert_eq!(validate_comment(""), Err(ValidationError::EmptyComment));
        assert_eq!(
            validate_comment("   \t\r\n "),
            Err(ValidationError::EmptyComment)
        );
        let longest = "x".repeat(MAX_COMMENT_LEN);
        assert_eq!(validate_comment(&longest).unwrap(), longest);
        let too_long = "x".repeat(MAX_COMMENT_LEN + 1);
        assert_eq!(
            validate_comment(&too_long),
            Err(ValidationError::CommentTooLong {
                max: MAX_COMMENT_LEN,
                actual: MAX_COMMENT_LEN + 1,
            })
        );
    }
}
