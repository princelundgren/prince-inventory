use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use url::Url;

use crate::{
    EntityType, FieldKey, MAX_EXTRA_BYTES, MAX_FIELD_KEY_LEN, ValidationError, validate_name,
};

/// The most custom fields one entity type can define.
pub const MAX_FIELDS_PER_ENTITY: usize = 100;
/// The most choices a choice field can offer.
pub const MAX_CHOICES: usize = 100;

/// The longest text or URL value, in characters.
pub const MAX_FIELD_VALUE_LEN: usize = 4096;

const ONE_CHOICE: &str = "one of the field's choices";
/// The default of a date field that means the day a record is created.
const TODAY: &str = "today";

/// What a custom field holds.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Text,
    Integer,
    Float,
    Boolean,
    Date,
    Url,
    Choice,
}

impl FieldType {
    const ALL: [Self; 7] = [
        Self::Text,
        Self::Integer,
        Self::Float,
        Self::Boolean,
        Self::Date,
        Self::Url,
        Self::Choice,
    ];

    /// The stored and serialized name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Integer => "integer",
            Self::Float => "float",
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::Url => "url",
            Self::Choice => "choice",
        }
    }

    /// Reads the name [`FieldType::as_str`] gives.
    pub fn parse(raw: &str) -> Result<Self, ValidationError> {
        Self::ALL
            .into_iter()
            .find(|field_type| field_type.as_str() == raw)
            .ok_or(ValidationError::UnknownFieldType)
    }

    /// `text` as a value of this type, or as a string when it cannot be one, which a check of the
    /// value then refuses for any type that needs more.
    pub fn read_value(self, text: &str) -> Value {
        let read = match self {
            Self::Integer => text.parse::<i64>().ok().map(Value::from),
            // A whole number first, as an `f64` rounds a large one. `from_f64` is `None` for
            // infinity and NaN.
            Self::Float => text
                .parse::<i64>()
                .map(Value::from)
                .or_else(|_| text.parse::<u64>().map(Value::from))
                .ok()
                .or_else(|| {
                    text.parse()
                        .ok()
                        .and_then(serde_json::Number::from_f64)
                        .map(Value::Number)
                }),
            Self::Boolean => text.parse::<bool>().ok().map(Value::Bool),
            Self::Text | Self::Date | Self::Url | Self::Choice => None,
        };
        read.unwrap_or_else(|| Value::String(text.to_owned()))
    }
}

/// What deleting a custom field does with the values records hold for it.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldDeleteMode {
    /// Delete only a field no record has a value for.
    #[default]
    RefuseIfUsed,
    /// Remove the field's value from every record that has one.
    DiscardValues,
}

/// What deleting a custom field did.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDeletion {
    /// How many records lost a value
    pub discarded: u64,
}

/// One distinct stored value of a custom field and how many records hold it.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldValueCount {
    pub value: String,
    pub count: i64,
}

/// The new order of an entity type's custom fields. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldOrder {
    /// The key of every field of the entity type, each once
    pub keys: Vec<FieldKey>,
}

/// The writable part of a custom field definition. Read from JSON, only `name` and `field_type`
/// are required and an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldDraft {
    pub name: String,
    pub field_type: FieldType,
    #[serde(default)]
    pub unit: Option<String>,
    /// What a new record gets. A date field also takes `today`, which is filled in as the date in
    /// UTC when the record is created.
    #[serde(default)]
    pub default_value: Option<Value>,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub multi_choice: bool,
    #[serde(default)]
    pub sort_order: i64,
}

impl FieldDraft {
    /// A field with the given name and type and nothing else set.
    pub fn new(name: impl Into<String>, field_type: FieldType) -> Self {
        Self {
            name: name.into(),
            field_type,
            unit: None,
            default_value: None,
            choices: Vec::new(),
            multi_choice: false,
            sort_order: 0,
        }
    }

    /// Returns the definition with its name, unit and choices trimmed.
    ///
    /// Only integer and float fields take a unit, and only choice fields take `choices` and
    /// `multi_choice`, with 1 to [`MAX_CHOICES`] distinct choices. A default must be a value of
    /// the field, or `today` for a date field; for a choice, that means a choice as trimmed.
    pub fn validate(&self) -> Result<Self, ValidationError> {
        let mut draft = self.clone();
        draft.name = validate_name(&self.name)?;
        draft.unit = self.validated_unit()?;
        draft.choices = self.validated_choices()?;
        if let Some(default) = &draft.default_value
            && !draft.is_today(default)
            && !draft.accepts(default)
        {
            return Err(ValidationError::InvalidDefault {
                expected: match draft.field_type {
                    FieldType::Date => "a calendar date as YYYY-MM-DD, or today",
                    _ => draft.expected_value(),
                },
            });
        }
        Ok(draft)
    }

    /// The value a record created on `today` gets when it gives none.
    pub fn default_on(&self, today: jiff::civil::Date) -> Option<Value> {
        let default = self.default_value.as_ref()?;
        Some(if self.is_today(default) {
            Value::String(today.to_string())
        } else {
            default.clone()
        })
    }

    fn is_today(&self, default: &Value) -> bool {
        self.field_type == FieldType::Date && default.as_str() == Some(TODAY)
    }

    fn validated_unit(&self) -> Result<Option<String>, ValidationError> {
        let Some(unit) = &self.unit else {
            return Ok(None);
        };
        if !matches!(self.field_type, FieldType::Integer | FieldType::Float) {
            return Err(ValidationError::UnitNotAllowed);
        }
        validate_name(unit)
            .map(Some)
            .map_err(|_| ValidationError::InvalidUnit)
    }

    fn validated_choices(&self) -> Result<Vec<String>, ValidationError> {
        if self.field_type != FieldType::Choice {
            if !self.choices.is_empty() || self.multi_choice {
                return Err(ValidationError::ChoicesNotAllowed);
            }
            return Ok(Vec::new());
        }
        let actual = self.choices.len();
        if !(1..=MAX_CHOICES).contains(&actual) {
            return Err(ValidationError::ChoiceCount { actual });
        }
        let mut seen = HashSet::new();
        self.choices
            .iter()
            .map(|raw| {
                let choice = validate_name(raw).map_err(|_| ValidationError::InvalidChoice)?;
                if !seen.insert(choice.clone()) {
                    return Err(ValidationError::DuplicateChoice);
                }
                Ok(choice)
            })
            .collect()
    }

    /// Fails unless `value` is a value of this field; `key` only names the field in the error.
    ///
    /// Null, a blank string and an empty list are never values: an unset field is left out.
    pub fn check_value(&self, key: &FieldKey, value: &Value) -> Result<(), ValidationError> {
        if self.accepts(value) {
            return Ok(());
        }
        Err(ValidationError::InvalidFieldValue {
            key: key.clone(),
            expected: self.expected_value(),
        })
    }

    /// As [`check_value`](Self::check_value), but a field that takes several choices takes one.
    pub(crate) fn check_one_value(
        &self,
        key: &FieldKey,
        value: &Value,
    ) -> Result<(), ValidationError> {
        if !self.multi_choice {
            return self.check_value(key, value);
        }
        if self.is_choice(value) {
            return Ok(());
        }
        Err(ValidationError::InvalidFieldValue {
            key: key.clone(),
            expected: ONE_CHOICE,
        })
    }

    fn accepts(&self, value: &Value) -> bool {
        match self.field_type {
            FieldType::Text => value
                .as_str()
                .is_some_and(|text| !text.trim().is_empty() && is_short_enough(text)),
            FieldType::Integer => value.as_i64().is_some(),
            FieldType::Float => value.is_number(),
            FieldType::Boolean => value.is_boolean(),
            FieldType::Date => value.as_str().is_some_and(is_date),
            FieldType::Url => value.as_str().is_some_and(is_web_url),
            FieldType::Choice if self.multi_choice => value
                .as_array()
                .is_some_and(|picked| self.are_distinct_choices(picked)),
            FieldType::Choice => self.is_choice(value),
        }
    }

    fn is_choice(&self, value: &Value) -> bool {
        value
            .as_str()
            .is_some_and(|picked| self.choices.iter().any(|choice| choice == picked))
    }

    fn are_distinct_choices(&self, picked: &[Value]) -> bool {
        let mut seen = HashSet::new();
        !picked.is_empty()
            && picked
                .iter()
                .all(|value| self.is_choice(value) && seen.insert(value.as_str()))
    }

    fn expected_value(&self) -> &'static str {
        match self.field_type {
            FieldType::Text => "text that is not blank, of at most 4096 characters",
            FieldType::Integer => "a whole number that fits in 64 signed bits",
            FieldType::Float => "a number",
            FieldType::Boolean => "true or false",
            FieldType::Date => "a calendar date as YYYY-MM-DD",
            FieldType::Url => "an absolute http or https URL of at most 4096 characters",
            FieldType::Choice if self.multi_choice => {
                "a non-empty list of distinct choices of the field"
            }
            FieldType::Choice => ONE_CHOICE,
        }
    }
}

/// A stored custom field; its entity type and key identify it and never change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "FlatFieldDefinition")]
pub struct FieldDefinition {
    pub entity_type: EntityType,
    pub key: FieldKey,
    #[serde(flatten)]
    pub field: FieldDraft,
}

// The flat JSON form, since `flatten` can't read into a struct that refuses unknown members.
/// A stored custom field; its entity type and key identify it and never change.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Deserialize)]
struct FlatFieldDefinition {
    entity_type: EntityType,
    key: FieldKey,
    name: String,
    field_type: FieldType,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    unit: Option<String>,
    #[cfg_attr(feature = "openapi", schema(required = true))]
    default_value: Option<Value>,
    choices: Vec<String>,
    multi_choice: bool,
    sort_order: i64,
}

// Derived from `FieldDefinition` itself, the schema would be an `allOf` that no value matches,
// since the draft's branch refuses the two other members.
#[cfg(feature = "openapi")]
impl utoipa::PartialSchema for FieldDefinition {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::Schema> {
        FlatFieldDefinition::schema()
    }
}

#[cfg(feature = "openapi")]
impl utoipa::ToSchema for FieldDefinition {
    fn schemas(schemas: &mut Vec<(String, utoipa::openapi::RefOr<utoipa::openapi::Schema>)>) {
        FlatFieldDefinition::schemas(schemas);
    }
}

impl From<FlatFieldDefinition> for FieldDefinition {
    fn from(flat: FlatFieldDefinition) -> Self {
        Self {
            entity_type: flat.entity_type,
            key: flat.key,
            field: FieldDraft {
                name: flat.name,
                field_type: flat.field_type,
                unit: flat.unit,
                default_value: flat.default_value,
                choices: flat.choices,
                multi_choice: flat.multi_choice,
                sort_order: flat.sort_order,
            },
        }
    }
}

/// Fails unless every key of `extra` is one of the entity's `definitions` and its value fits it.
pub fn check_extra(
    definitions: &[FieldDefinition],
    extra: &Map<String, Value>,
) -> Result<(), ValidationError> {
    for (key, value) in extra {
        let definition = defined(definitions, key)?;
        definition.field.check_value(&definition.key, value)?;
    }
    Ok(())
}

/// Like [`check_extra`] for a merge patch of `extra`, where `null` removes a key; the key it
/// removes must still be a defined one.
pub fn check_extra_patch(
    definitions: &[FieldDefinition],
    patch: &Map<String, Value>,
) -> Result<(), ValidationError> {
    for (key, value) in patch {
        let definition = defined(definitions, key)?;
        if !value.is_null() {
            definition.field.check_value(&definition.key, value)?;
        }
    }
    Ok(())
}

/// Fails if `extra` takes more than [`MAX_EXTRA_BYTES`] bytes as JSON.
pub fn check_extra_size(extra: &Map<String, Value>) -> Result<(), ValidationError> {
    let actual = serde_json::to_string(extra)
        .expect("a map of JSON values serializes")
        .len();
    if actual > MAX_EXTRA_BYTES {
        return Err(ValidationError::ExtraTooLarge {
            max: MAX_EXTRA_BYTES,
            actual,
        });
    }
    Ok(())
}

fn defined<'a>(
    definitions: &'a [FieldDefinition],
    key: &str,
) -> Result<&'a FieldDefinition, ValidationError> {
    definitions
        .iter()
        .find(|definition| definition.key.as_str() == key)
        .ok_or_else(|| ValidationError::UnknownField {
            key: key.chars().take(MAX_FIELD_KEY_LEN).collect(),
        })
}

fn is_short_enough(raw: &str) -> bool {
    raw.chars().count() <= MAX_FIELD_VALUE_LEN
}

pub(crate) fn is_date(raw: &str) -> bool {
    // The parser also takes `20260105` and a time suffix, and years before 0 print with a sign.
    !raw.starts_with('-')
        && raw
            .parse::<jiff::civil::Date>()
            .is_ok_and(|date| date.to_string() == raw)
}

fn is_web_url(raw: &str) -> bool {
    // The URL parser strips some whitespace and repairs `http:host` and `http:///host`.
    let has_authority = raw.split_once("://").is_some_and(|(scheme, rest)| {
        (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !rest.starts_with(['/', '\\'])
    });
    has_authority
        && is_short_enough(raw)
        && !raw.chars().any(|c| c.is_whitespace() || c.is_control())
        && Url::parse(raw).is_ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn choice_field(multi_choice: bool) -> FieldDraft {
        let mut field = FieldDraft::new("Radio", FieldType::Choice);
        field.choices = vec!["Wi-Fi".to_owned(), "LoRa".to_owned()];
        field.multi_choice = multi_choice;
        field
    }

    #[track_caller]
    fn assert_values(field: &FieldDraft, accepted: &[Value], refused: &[Value]) {
        let key = FieldKey::parse("probe").unwrap();
        for value in accepted {
            assert_eq!(field.check_value(&key, value), Ok(()), "{value}");
        }
        for value in refused.iter().chain(&[json!(null), json!({})]) {
            assert!(
                matches!(
                    field.check_value(&key, value),
                    Err(ValidationError::InvalidFieldValue { .. })
                ),
                "{value}"
            );
        }
    }

    #[test]
    fn a_float_field_reads_a_large_whole_number_exactly() {
        for (text, value) in [
            ("9007199254740993", json!(9_007_199_254_740_993_i64)),
            ("-9007199254740993", json!(-9_007_199_254_740_993_i64)),
            ("18446744073709551615", json!(u64::MAX)),
            ("2.5", json!(2.5)),
            ("1e3", json!(1000.0)),
        ] {
            assert_eq!(FieldType::Float.read_value(text), value, "{text}");
        }
    }

    #[test]
    fn extra_may_be_as_large_as_the_limit_and_not_a_byte_larger() {
        // `{"k":""}` takes 8 bytes around the text.
        let sized = |bytes: usize| Map::from_iter([("k".to_owned(), json!("a".repeat(bytes - 8)))]);

        assert_eq!(check_extra_size(&sized(MAX_EXTRA_BYTES)), Ok(()));
        assert_eq!(
            check_extra_size(&sized(MAX_EXTRA_BYTES + 1)),
            Err(ValidationError::ExtraTooLarge {
                max: MAX_EXTRA_BYTES,
                actual: MAX_EXTRA_BYTES + 1,
            })
        );
    }

    #[test]
    fn delete_mode_names_match_their_json_form() {
        for (mode, name) in [
            (FieldDeleteMode::RefuseIfUsed, "refuse_if_used"),
            (FieldDeleteMode::DiscardValues, "discard_values"),
        ] {
            assert_eq!(serde_json::to_value(mode).unwrap(), json!(name));
            assert_eq!(
                serde_json::from_value::<FieldDeleteMode>(json!(name)).unwrap(),
                mode
            );
        }
    }

    #[test]
    fn each_field_type_takes_only_its_own_values() {
        let cases = [
            (
                FieldType::Text,
                vec![json!("M3"), json!(" x ")],
                vec![json!(""), json!(" \t"), json!(1), json!(["a"])],
            ),
            (
                FieldType::Integer,
                vec![json!(0), json!(i64::MIN), json!(i64::MAX)],
                vec![json!(1.0), json!(i64::MAX as u64 + 1), json!("1")],
            ),
            (
                FieldType::Float,
                vec![json!(2.5), json!(-3), json!(u64::MAX)],
                vec![json!("2.5"), json!(true)],
            ),
            (
                FieldType::Boolean,
                vec![json!(true), json!(false)],
                vec![json!(0), json!("true")],
            ),
            (
                FieldType::Date,
                vec![json!("2026-01-05"), json!("2028-02-29")],
                vec![
                    json!("2026-02-29"),
                    json!("2026-13-01"),
                    json!("2026-1-5"),
                    json!("20260105"),
                    json!("2026-01-05T10:00"),
                    json!("+002026-01-05"),
                    json!("-000001-01-01"),
                    json!(" 2026-01-05"),
                    json!(""),
                    json!(20260105),
                ],
            ),
            (
                FieldType::Url,
                vec![
                    json!("https://example.com/a?b=1#c"),
                    json!("HTTP://10.0.0.1:8080"),
                ],
                vec![
                    json!("javascript:alert(1)"),
                    json!("javascript://example.com/%0Aalert(1)"),
                    json!("ftp://example.com"),
                    json!("example.com"),
                    json!("/path"),
                    json!("http:example.com"),
                    json!("http:///example.com"),
                    json!("http://\\example.com"),
                    json!("https://"),
                    json!("https://exa mple.com"),
                    json!("https://exam\tple.com"),
                    json!("https://example.com\n"),
                    json!("https://example.com/\0"),
                    json!(""),
                ],
            ),
        ];
        for (field_type, accepted, refused) in cases {
            assert_values(&FieldDraft::new("f", field_type), &accepted, &refused);
        }
    }

    #[test]
    fn choice_values_must_be_listed_and_distinct() {
        assert_values(
            &choice_field(false),
            &[json!("LoRa")],
            &[json!("lora"), json!(""), json!(["LoRa"])],
        );
        assert_values(
            &choice_field(true),
            &[json!(["LoRa"]), json!(["LoRa", "Wi-Fi"])],
            &[
                json!("LoRa"),
                json!([]),
                json!([""]),
                json!(["LoRa", "LoRa"]),
                json!(["LoRa", "Zigbee"]),
                json!(["LoRa", null]),
            ],
        );
    }

    #[test]
    fn text_and_url_values_are_bounded_in_characters() {
        let text = FieldDraft::new("f", FieldType::Text);
        let url = FieldDraft::new("f", FieldType::Url);
        let link = |len: usize| format!("https://x.io/{}", "a".repeat(len - 13));

        assert_values(
            &text,
            &[json!("é".repeat(MAX_FIELD_VALUE_LEN))],
            &[json!("é".repeat(MAX_FIELD_VALUE_LEN + 1))],
        );
        assert_values(
            &url,
            &[json!(link(MAX_FIELD_VALUE_LEN))],
            &[json!(link(MAX_FIELD_VALUE_LEN + 1))],
        );
        for field in [text, url] {
            assert!(
                field
                    .expected_value()
                    .contains(&MAX_FIELD_VALUE_LEN.to_string())
            );
        }
    }

    #[test]
    fn a_field_definition_has_a_flat_json_form() {
        let mut field = choice_field(true);
        field.default_value = Some(json!(["LoRa"]));
        field.sort_order = 2;
        let definition = FieldDefinition {
            entity_type: EntityType::Item,
            key: FieldKey::parse("radio").unwrap(),
            field,
        };

        let encoded = serde_json::to_value(&definition).unwrap();

        assert_eq!(
            encoded,
            json!({
                "entity_type": "item",
                "key": "radio",
                "name": "Radio",
                "field_type": "choice",
                "unit": null,
                "default_value": ["LoRa"],
                "choices": ["Wi-Fi", "LoRa"],
                "multi_choice": true,
                "sort_order": 2,
            })
        );
        assert_eq!(
            serde_json::from_value::<FieldDefinition>(encoded).unwrap(),
            definition
        );
    }

    #[test]
    fn a_field_draft_needs_a_name_and_a_type_and_refuses_an_unknown_member() {
        let draft: FieldDraft =
            serde_json::from_value(json!({"name": "Radio", "field_type": "text"})).unwrap();
        assert_eq!(draft, FieldDraft::new("Radio", FieldType::Text));

        for refused in [
            json!({"name": "Radio"}),
            json!({"field_type": "text"}),
            json!({"name": "Radio", "field_type": "text", "multichoice": true}),
        ] {
            assert!(
                serde_json::from_value::<FieldDraft>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_refused_value_names_the_field_and_not_the_value() {
        let key = FieldKey::parse("serial").unwrap();
        let error = FieldDraft::new("Serial", FieldType::Integer)
            .check_value(&key, &json!("x".repeat(10_000)))
            .unwrap_err();

        assert_eq!(
            error.to_string(),
            "field 'serial' must be a whole number that fits in 64 signed bits"
        );
    }

    #[test]
    fn a_valid_definition_is_returned_trimmed() {
        let mut memory = FieldDraft::new("  Memory ", FieldType::Float);
        memory.unit = Some(" GB ".to_owned());
        memory.default_value = Some(json!(8));
        let mut radio = choice_field(true);
        radio.choices = vec![" Wi-Fi ".to_owned()];
        radio.default_value = Some(json!(["Wi-Fi"]));

        let memory = memory.validate().unwrap();
        assert_eq!(
            (memory.name.as_str(), memory.unit.as_deref()),
            ("Memory", Some("GB"))
        );
        assert_eq!(radio.validate().unwrap().choices, ["Wi-Fi"]);
    }

    #[test]
    fn a_date_default_of_today_is_the_day_given_and_never_a_value() {
        let mut bought = FieldDraft::new("Bought", FieldType::Date);
        bought.default_value = Some(json!("today"));
        let day = jiff::civil::date(2027, 1, 5);

        let mut bought = bought.validate().unwrap();

        assert_eq!(bought.default_on(day), Some(json!("2027-01-05")));
        assert_values(&bought, &[], &[json!("today")]);
        bought.default_value = Some(json!("2026-03-04"));
        assert_eq!(bought.default_on(day), Some(json!("2026-03-04")));

        let mut note = FieldDraft::new("Note", FieldType::Text);
        note.default_value = Some(json!("today"));
        assert_eq!(note.default_on(day), Some(json!("today")));
    }

    #[test]
    fn misused_definition_parts_are_refused() {
        use ValidationError as E;
        type Misuse = fn(&mut FieldDraft);
        let cases: [(FieldType, Misuse, E); 10] = [
            (FieldType::Text, |f| f.name = " ".to_owned(), E::EmptyName),
            (
                FieldType::Text,
                |f| f.unit = Some("GB".to_owned()),
                E::UnitNotAllowed,
            ),
            (
                FieldType::Integer,
                |f| f.unit = Some(" ".to_owned()),
                E::InvalidUnit,
            ),
            (
                FieldType::Text,
                |f| f.choices = vec!["a".to_owned()],
                E::ChoicesNotAllowed,
            ),
            (
                FieldType::Boolean,
                |f| f.multi_choice = true,
                E::ChoicesNotAllowed,
            ),
            (FieldType::Choice, |_| {}, E::ChoiceCount { actual: 0 }),
            (
                FieldType::Choice,
                |f| f.choices = vec![" ".to_owned()],
                E::InvalidChoice,
            ),
            (
                FieldType::Choice,
                |f| f.choices = vec!["a".to_owned(), " a ".to_owned()],
                E::DuplicateChoice,
            ),
            (
                FieldType::Date,
                |f| f.default_value = Some(json!("2026-02-29")),
                E::InvalidDefault {
                    expected: "a calendar date as YYYY-MM-DD, or today",
                },
            ),
            (
                FieldType::Integer,
                |f| f.default_value = Some(json!(null)),
                E::InvalidDefault {
                    expected: "a whole number that fits in 64 signed bits",
                },
            ),
        ];
        for (field_type, misuse, expected) in cases {
            let mut field = FieldDraft::new("f", field_type);
            misuse(&mut field);
            assert_eq!(field.validate(), Err(expected), "{field:?}");
        }
    }

    #[test]
    fn choice_count_and_length_are_bounded() {
        let mut field = choice_field(false);
        field.choices = (0..MAX_CHOICES).map(|n| n.to_string()).collect();
        assert!(field.validate().is_ok());
        field.choices.push("one more".to_owned());
        assert_eq!(
            field.validate(),
            Err(ValidationError::ChoiceCount {
                actual: MAX_CHOICES + 1
            })
        );

        field.choices = vec!["é".repeat(crate::MAX_NAME_LEN)];
        assert!(field.validate().is_ok());
        field.choices = vec!["é".repeat(crate::MAX_NAME_LEN + 1)];
        assert_eq!(field.validate(), Err(ValidationError::InvalidChoice));
    }

    #[test]
    fn extra_takes_only_defined_keys_with_fitting_values() {
        let definitions = [FieldDefinition {
            entity_type: EntityType::Item,
            key: FieldKey::parse("watts").unwrap(),
            field: FieldDraft::new("Watts", FieldType::Integer),
        }];
        let check = |extra: Value| check_extra(&definitions, extra.as_object().unwrap());

        assert_eq!(check(json!({})), Ok(()));
        assert_eq!(check(json!({"watts": 70})), Ok(()));
        assert!(matches!(
            check(json!({"watts": "70"})),
            Err(ValidationError::InvalidFieldValue { .. })
        ));
        assert_eq!(
            check(json!({"watts": 70, "volts": 5})),
            Err(ValidationError::UnknownField {
                key: "volts".to_owned()
            })
        );
        assert_eq!(
            check(json!({"é".repeat(1000): 1})),
            Err(ValidationError::UnknownField {
                key: "é".repeat(MAX_FIELD_KEY_LEN)
            })
        );
    }

    #[test]
    fn field_types_round_trip_their_names() {
        for field_type in FieldType::ALL {
            assert_eq!(FieldType::parse(field_type.as_str()), Ok(field_type));
            assert_eq!(
                serde_json::to_value(field_type).unwrap(),
                json!(field_type.as_str())
            );
        }
        assert_eq!(
            FieldType::parse("Text"),
            Err(ValidationError::UnknownFieldType)
        );
    }
}
