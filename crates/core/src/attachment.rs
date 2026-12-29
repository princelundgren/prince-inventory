use serde::{Deserialize, Serialize};

use crate::{EntityType, ItemId, LocationId, MAX_NAME_LEN, ValidationError};

macro_rules! validated_string {
    ($(#[$doc:meta])* $name:ident, $is_valid:ident, $error:ident) => {
        $(#[$doc])*
        #[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// Returns the value unchanged if it is valid.
            pub fn parse(raw: &str) -> Result<Self, ValidationError> {
                if !$is_valid(raw) {
                    return Err(ValidationError::$error);
                }
                Ok(Self(raw.to_owned()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = ValidationError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::parse(&value)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

validated_string!(
    /// A SHA-256 digest as 64 lowercase hex characters, so it is always a safe file name.
    Sha256Digest,
    is_digest,
    InvalidDigest
);
validated_string!(
    /// The name a file was uploaded with: a single path component, kept as metadata only.
    Filename,
    is_filename,
    InvalidFilename
);
validated_string!(
    /// A `type/subtype` media type, safe to send in an HTTP header.
    MimeType,
    is_mime_type,
    InvalidMimeType
);

fn is_digest(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_filename(raw: &str) -> bool {
    !matches!(raw, "" | "." | "..")
        && raw.chars().count() <= MAX_NAME_LEN
        && !raw
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control() || reorders_text(c))
}

/// The Unicode embeddings, overrides and isolates, which can make `.exe` look like `.pdf`.
fn reorders_text(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn is_mime_type(raw: &str) -> bool {
    let essence = raw.split(';').next().unwrap_or(raw).trim_end_matches(' ');
    raw.len() <= MAX_NAME_LEN
        && raw.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        && essence
            .split_once('/')
            .is_some_and(|(kind, subtype)| is_http_token(kind) && is_http_token(subtype))
}

/// The `token` of RFC 9110, section 5.6.2.
fn is_http_token(raw: &str) -> bool {
    !raw.is_empty()
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// The record an attachment belongs to.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "entity_type", content = "entity_id", rename_all = "snake_case")]
pub enum AttachmentTarget {
    Item(ItemId),
    Location(LocationId),
}

impl AttachmentTarget {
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

/// Metadata of a stored file. Timestamps are UTC RFC 3339.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: AttachmentId,
    #[serde(flatten)]
    pub target: AttachmentTarget,
    pub filename: Filename,
    pub mime_type: MimeType,
    pub sha256: Sha256Digest,
    pub size_bytes: i64,
    pub created_at: String,
}

/// Identifies an attachment; never reused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AttachmentId(pub i64);

/// The image media types a browser can show without giving anything in them the rights of the web
/// app, so not SVG. They are served inline and eligible for `primary_image_id` and thumbnails.
pub const INLINE_IMAGE_MIME_TYPES: [&str; 5] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/avif",
];

/// Returns the canonical lowercase media type if `raw` is an inline image type, ignoring case and
/// any `;...` parameters.
pub fn inline_image_mime(raw: &str) -> Option<&'static str> {
    let essence = raw.split(';').next().unwrap_or(raw).trim();
    INLINE_IMAGE_MIME_TYPES
        .into_iter()
        .find(|safe| safe.eq_ignore_ascii_case(essence))
}

/// Fixed maximum-edge size for a generated attachment thumbnail.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThumbnailSize {
    /// Up to 128 px on the longest edge.
    Sm,
    /// Up to 480 px on the longest edge.
    #[default]
    Md,
    /// Up to 1200 px on the longest edge.
    Lg,
}

impl ThumbnailSize {
    pub const fn max_edge(self) -> u32 {
        match self {
            Self::Sm => 128,
            Self::Md => 480,
            Self::Lg => 1200,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sm => "sm",
            Self::Md => "md",
            Self::Lg => "lg",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_accepts_only_64_lowercase_hex_characters() {
        assert!(Sha256Digest::parse(&"0a".repeat(32)).is_ok());
        for bad in [
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(64),
            format!("../{}", "a".repeat(61)),
        ] {
            assert!(Sha256Digest::parse(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn filename_must_be_one_plain_path_component() {
        for good in ["manual v2..final.pdf", "\u{5d0}\u{5d1}\u{200f} 1.pdf"] {
            assert!(Filename::parse(good).is_ok(), "{good:?}");
        }
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "a\nb",
            "a\0b",
            "a\u{202e}fdp.exe",
        ] {
            assert!(Filename::parse(bad).is_err(), "{bad:?}");
        }
        for c in ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}') {
            assert!(Filename::parse(&format!("a{c}b")).is_err(), "{c:?}");
        }
        assert!(serde_json::from_str::<Filename>("\"../x\"").is_err());
    }

    #[test]
    fn mime_type_needs_a_type_and_subtype_and_no_line_breaks() {
        for good in [
            "text/plain; charset=utf-8",
            "text/plain ;charset=utf-8",
            "image/svg+xml",
        ] {
            assert!(MimeType::parse(good).is_ok(), "{good:?}");
        }
        for bad in [
            "",
            "text",
            "/plain",
            "text/",
            " / ",
            " text/plain",
            "a b/c",
            "text/plain/extra",
            "text/; charset=utf-8",
            "text/plain\r\nX: y",
        ] {
            assert!(MimeType::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn attachment_names_its_target_beside_its_other_fields() {
        let json = serde_json::json!({
            "id": 1,
            "entity_type": "location",
            "entity_id": 7,
            "filename": "a.txt",
            "mime_type": "text/plain",
            "sha256": "0a".repeat(32),
            "size_bytes": 3,
            "created_at": "2026-01-01T00:00:00.000Z",
        });

        let attachment: Attachment = serde_json::from_value(json.clone()).unwrap();

        assert_eq!(attachment.target, AttachmentTarget::Location(LocationId(7)));
        assert_eq!(serde_json::to_value(&attachment).unwrap(), json);
    }

    #[test]
    fn inline_image_mime_matches_only_safe_image_types() {
        for (raw, expected) in [
            ("image/png", Some("image/png")),
            ("IMAGE/JPEG; quality=80", Some("image/jpeg")),
            ("image/gif", Some("image/gif")),
            ("image/webp ; foo=bar", Some("image/webp")),
            ("image/avif", Some("image/avif")),
            ("application/pdf", None),
            ("image/svg+xml", None),
            ("text/html; image/png", None),
            ("text/plain", None),
        ] {
            assert_eq!(inline_image_mime(raw), expected, "{raw}");
        }
    }

    #[test]
    fn thumbnail_size_has_fixed_bounds_and_names() {
        assert_eq!(ThumbnailSize::default(), ThumbnailSize::Md);
        for (size, name, edge) in [
            (ThumbnailSize::Sm, "sm", 128),
            (ThumbnailSize::Md, "md", 480),
            (ThumbnailSize::Lg, "lg", 1200),
        ] {
            assert_eq!(size.as_str(), name);
            assert_eq!(size.max_edge(), edge);
            let encoded = serde_json::to_string(&size).unwrap();
            assert_eq!(encoded, format!("\"{name}\""));
            assert_eq!(
                serde_json::from_str::<ThumbnailSize>(&encoded).unwrap(),
                size
            );
        }
        assert!(serde_json::from_str::<ThumbnailSize>("\"xl\"").is_err());
    }
}
