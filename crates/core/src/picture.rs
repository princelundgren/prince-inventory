use serde::{Deserialize, Serialize};

use crate::ValidationError;

pub const MAX_PICTURE_ID_LEN: usize = 64;

/// The id of a name in the picture library: 1 to 64 lower-case ASCII letters, digits and hyphens.
/// It need not be in this version's library.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PictureId(String);

impl PictureId {
    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        let well_formed = (1..=MAX_PICTURE_ID_LEN).contains(&raw.len())
            && raw
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !well_formed {
            return Err(ValidationError::InvalidPictureId);
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PictureId {
    type Error = ValidationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<PictureId> for String {
    fn from(value: PictureId) -> Self {
        value.0
    }
}

/// A name in the picture library.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub id: PictureId,
    pub name: String,
    pub category: String,
    /// What else someone might type to find it.
    pub words: Vec<String>,
    /// The id of the drawing the name shows, left out when the name has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "openapi", schema(nullable = false))]
    pub drawing: Option<PictureId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_id_takes_only_its_form() {
        for id in ["saw", "usb-c-cable", "m8", &"a".repeat(MAX_PICTURE_ID_LEN)] {
            assert_eq!(PictureId::parse(id).unwrap().as_str(), id);
        }
        let too_long = "a".repeat(MAX_PICTURE_ID_LEN + 1);
        for id in ["", "Saw", "a saw", "a_saw", "../saw", "såg", &too_long] {
            assert_eq!(PictureId::parse(id), Err(ValidationError::InvalidPictureId));
            assert!(serde_json::from_value::<PictureId>(id.into()).is_err());
        }
    }
}
