mod archive;
mod archive_reader;
mod attachment;
mod auth;
mod comment;
mod field;
mod hidden;
mod homebox;
mod inventory;
mod item_filter;
mod page;
mod patch;
mod picture;
mod preset;
mod problem;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use archive::*;
pub use archive_reader::*;
pub use attachment::*;
pub use auth::*;
pub use comment::*;
pub use field::*;
pub use hidden::*;
pub use homebox::*;
pub use inventory::*;
pub use item_filter::*;
pub use page::*;
pub use patch::*;
pub use picture::*;
pub use preset::*;
pub use problem::*;

pub const MAX_FIELD_KEY_LEN: usize = 64;
pub const MAX_NAME_LEN: usize = 256;
/// The longest item or location description, in characters.
pub const MAX_DESCRIPTION_LEN: usize = 16384;
/// The longest comment body, in characters.
pub const MAX_COMMENT_LEN: usize = MAX_DESCRIPTION_LEN;
/// How many locations deep a location can be, a top-level one counting as the first.
pub const MAX_LOCATION_DEPTH: usize = 32;
pub const MAX_SEARCH_QUERY_LEN: usize = 100;
/// The most pictures of one item that can be put in order, and that a read of it lists.
pub const MAX_ORDERED_PICTURES: usize = 1000;
/// The most bytes a record's `extra` can take as JSON.
pub const MAX_EXTRA_BYTES: usize = 64 * 1024;
/// The fewest characters a password can have.
pub const MIN_PASSWORD_CHARS: usize = 12;
/// The most bytes a password can take.
pub const MAX_PASSWORD_BYTES: usize = 1024;

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthStatus {
    pub status: String,
    pub version: String,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityType {
    Item,
    Location,
}

impl EntityType {
    /// The stored and serialized name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Location => "location",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ValidationError {
    #[error("field key cannot be empty")]
    EmptyFieldKey,
    #[error("field key exceeds maximum length of {max} characters (got {actual})")]
    FieldKeyTooLong { max: usize, actual: usize },
    #[error("field key '{0}' must contain only lowercase ASCII letters, digits, and underscores")]
    InvalidFieldKey(String),
    #[error("name cannot be empty")]
    EmptyName,
    #[error("name exceeds maximum length of {max} characters (got {actual})")]
    NameTooLong { max: usize, actual: usize },
    #[error("description exceeds maximum length of {max} characters (got {actual})")]
    DescriptionTooLong { max: usize, actual: usize },
    #[error("comment body cannot be empty")]
    EmptyComment,
    #[error("comment exceeds maximum length of {max} characters (got {actual})")]
    CommentTooLong { max: usize, actual: usize },
    #[error("extra exceeds maximum size of {max} bytes (got {actual})")]
    ExtraTooLarge { max: usize, actual: usize },
    #[error("locations cannot be nested more than {max} deep", max = MAX_LOCATION_DEPTH)]
    LocationTooDeep,
    #[error("quantity cannot be negative (got {0})")]
    NegativeQuantity(i64),
    #[error("search query exceeds maximum length of {max} characters (got {actual})")]
    SearchQueryTooLong { max: usize, actual: usize },
    #[error("limit must be from 1 to {max} (got {0})", max = MAX_PAGE_LIMIT)]
    PageLimit(i64),
    #[error("offset cannot be negative (got {0})")]
    NegativeOffset(i64),
    #[error("digest must be a SHA-256 digest in lowercase hex")]
    InvalidDigest,
    #[error(
        "file name must be a single name of at most {max} characters without path separators, control characters or characters that reorder text",
        max = MAX_NAME_LEN
    )]
    InvalidFilename,
    #[error("media type must have the form type/subtype and at most {max} characters", max = MAX_NAME_LEN)]
    InvalidMimeType,
    #[error(
        "picture id must be 1 to {max} lower-case ASCII letters, digits and hyphens",
        max = MAX_PICTURE_ID_LEN
    )]
    InvalidPictureId,
    #[error("at most {max} pictures can be put in order (got {0})", max = MAX_ORDERED_PICTURES)]
    TooManyPictures(usize),
    #[error("attachment {0} is in the picture order twice")]
    DuplicatePicture(i64),
    #[error("attachment {0} is not an image attached to this item")]
    NotAnItemImage(i64),
    #[error("a label code is 10 characters of 0-9 and a-z without i, l, o and u")]
    InvalidLabelCode,
    #[error("unknown field type")]
    UnknownFieldType,
    #[error("field '{}' must be {expected}", key.as_str())]
    InvalidFieldValue {
        key: FieldKey,
        expected: &'static str,
    },
    #[error("there is no field '{key}'")]
    UnknownField { key: String },
    #[error("field '{}' holds no numbers or dates, so it takes no minimum or maximum", key.as_str())]
    NotARangeField { key: FieldKey },
    #[error("a field filter must have the form key=value")]
    InvalidFieldFilter,
    #[error("'{0}' is not a timestamp such as 2027-01-31T00:00:00Z")]
    InvalidTimestamp(String),
    #[error("nested is only taken together with location")]
    NestedWithoutLocation,
    #[error("filters apply only to item fields")]
    LocationFieldFiltersNotAllowed,
    #[error(
        "a filter takes at most {max} of each: tags, field values, minimums and maximums",
        max = MAX_FILTER_VALUES
    )]
    TooManyFilterValues,
    #[error(
        "a filter button is tag, archived, name, location, quantity, created, updated or field:<key>"
    )]
    InvalidFilterButton,
    #[error("a filter button can be given once")]
    DuplicateFilterButton,
    #[error("at most {max} filter buttons can be given", max = MAX_FILTER_BUTTONS)]
    TooManyFilterButtons,
    #[error("only integer and float fields take a unit")]
    UnitNotAllowed,
    #[error("unit must not be blank or longer than {max} characters", max = MAX_NAME_LEN)]
    InvalidUnit,
    #[error("only choice fields take choices or multi_choice")]
    ChoicesNotAllowed,
    #[error("a choice field needs 1 to {max} choices (got {actual})", max = MAX_CHOICES)]
    ChoiceCount { actual: usize },
    #[error("a choice must not be blank or longer than {max} characters", max = MAX_NAME_LEN)]
    InvalidChoice,
    #[error("choices must be distinct")]
    DuplicateChoice,
    #[error("default value must be {expected}")]
    InvalidDefault { expected: &'static str },
    #[error("an entity type can have at most {max} fields", max = MAX_FIELDS_PER_ENTITY)]
    TooManyFields,
    #[error(
        "a password must have at least {min} characters and at most {max} bytes",
        min = MIN_PASSWORD_CHARS,
        max = MAX_PASSWORD_BYTES
    )]
    PasswordLength,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FieldKey(String);

impl FieldKey {
    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        if raw.is_empty() {
            return Err(ValidationError::EmptyFieldKey);
        }
        if !raw
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(ValidationError::InvalidFieldKey(raw.to_owned()));
        }
        if raw.len() > MAX_FIELD_KEY_LEN {
            return Err(ValidationError::FieldKeyTooLong {
                max: MAX_FIELD_KEY_LEN,
                actual: raw.len(),
            });
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for FieldKey {
    type Error = ValidationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<FieldKey> for String {
    fn from(value: FieldKey) -> Self {
        value.0
    }
}

pub fn validate_name(raw: &str) -> Result<String, ValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ValidationError::EmptyName);
    }
    let char_count = trimmed.chars().count();
    if char_count > MAX_NAME_LEN {
        return Err(ValidationError::NameTooLong {
            max: MAX_NAME_LEN,
            actual: char_count,
        });
    }
    Ok(trimmed.to_owned())
}

/// Fails if `raw` is longer than [`MAX_DESCRIPTION_LEN`] characters.
pub fn validate_description(raw: &str) -> Result<(), ValidationError> {
    let actual = raw.chars().count();
    if actual > MAX_DESCRIPTION_LEN {
        return Err(ValidationError::DescriptionTooLong {
            max: MAX_DESCRIPTION_LEN,
            actual,
        });
    }
    Ok(())
}

/// Fails unless `raw` has at least [`MIN_PASSWORD_CHARS`] characters and at most
/// [`MAX_PASSWORD_BYTES`] bytes.
pub fn validate_password(raw: &str) -> Result<(), ValidationError> {
    if raw.len() > MAX_PASSWORD_BYTES || raw.chars().count() < MIN_PASSWORD_CHARS {
        return Err(ValidationError::PasswordLength);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_key_accepts_valid_keys() {
        let key = FieldKey::parse("purchase_price_2026").unwrap();
        assert_eq!(key.as_str(), "purchase_price_2026");

        let max_key = "a".repeat(MAX_FIELD_KEY_LEN);
        assert_eq!(FieldKey::parse(&max_key).unwrap().as_str(), max_key);
    }

    #[test]
    fn field_key_rejects_invalid_keys() {
        assert_eq!(FieldKey::parse(""), Err(ValidationError::EmptyFieldKey));
        assert_eq!(
            FieldKey::parse(&"a".repeat(MAX_FIELD_KEY_LEN + 1)),
            Err(ValidationError::FieldKeyTooLong {
                max: MAX_FIELD_KEY_LEN,
                actual: MAX_FIELD_KEY_LEN + 1,
            })
        );
        for bad in ["Upper", "has-dash", "has space", "café", &"é".repeat(33)] {
            assert_eq!(
                FieldKey::parse(bad),
                Err(ValidationError::InvalidFieldKey(bad.to_owned()))
            );
        }
    }

    #[test]
    fn field_key_serde_validates_on_deserialize() {
        let ok: FieldKey = serde_json::from_str("\"serial_no\"").unwrap();
        assert_eq!(ok.as_str(), "serial_no");
        assert!(serde_json::from_str::<FieldKey>("\"Bad-Key\"").is_err());
    }

    #[test]
    fn validate_name_trims_and_enforces_bounds() {
        assert_eq!(validate_name("  Hex Wrench  ").unwrap(), "Hex Wrench");
        assert_eq!(validate_name("   \t\n "), Err(ValidationError::EmptyName));
        let too_long = "x".repeat(MAX_NAME_LEN + 1);
        assert_eq!(
            validate_name(&too_long),
            Err(ValidationError::NameTooLong {
                max: MAX_NAME_LEN,
                actual: MAX_NAME_LEN + 1,
            })
        );
    }

    #[test]
    fn password_length_is_counted_in_characters_below_and_bytes_above() {
        let refused = Err(ValidationError::PasswordLength);
        assert_eq!(validate_password(&"a".repeat(11)), refused);
        assert_eq!(validate_password(&"a".repeat(12)), Ok(()));
        assert_eq!(validate_password(&"å".repeat(12)), Ok(()));
        assert_eq!(validate_password(&"å".repeat(11)), refused);
        assert_eq!(validate_password(&"a".repeat(1024)), Ok(()));
        assert_eq!(validate_password(&"a".repeat(1025)), refused);
        assert_eq!(validate_password(&"å".repeat(512)), Ok(()));
        assert_eq!(validate_password(&"å".repeat(513)), refused);
    }

    #[test]
    fn quantity_rejects_negative_values_also_from_json() {
        assert_eq!(Quantity::new(0).unwrap().get(), 0);
        assert_eq!(
            Quantity::new(-1),
            Err(ValidationError::NegativeQuantity(-1))
        );
        assert!(serde_json::from_str::<Quantity>("-1").is_err());
        assert!(serde_json::from_str::<Quantity>("1.5").is_err());
    }

    #[test]
    fn core_types_round_trip_json() {
        let health = HealthStatus {
            status: "ok".to_owned(),
            version: "0.1.0".to_owned(),
        };
        let encoded = serde_json::to_string(&health).unwrap();
        assert_eq!(
            serde_json::from_str::<HealthStatus>(&encoded).unwrap(),
            health
        );

        assert_eq!(
            serde_json::to_string(&EntityType::Item).unwrap(),
            "\"item\""
        );
        assert_eq!(
            serde_json::to_string(&EntityType::Location).unwrap(),
            "\"location\""
        );
    }

    #[test]
    fn inventory_types_have_a_stable_json_form() {
        assert_eq!(serde_json::to_string(&Quantity::ONE).unwrap(), "1");
        assert_eq!(serde_json::from_str::<Quantity>("0").unwrap().get(), 0);
        assert_eq!(serde_json::to_string(&ItemId(42)).unwrap(), "42");
        for (mode, json) in [
            (DeleteMode::RefuseIfNotEmpty, "\"refuse_if_not_empty\""),
            (DeleteMode::ReassignTo(LocationId(3)), "{\"reassign_to\":3}"),
            (DeleteMode::Unlink, "\"unlink\""),
        ] {
            assert_eq!(serde_json::to_string(&mode).unwrap(), json);
        }
    }
}
