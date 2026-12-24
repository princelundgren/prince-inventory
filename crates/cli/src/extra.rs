use prince_inventory_client::InventoryClient;
use prince_inventory_core::{
    EntityType, FieldDefinition, FieldDraft, FieldType, ValidationError, check_extra_patch,
};
use serde_json::{Map, Value};

use crate::error::CliError;
use crate::output::escape_line;

/// The merge patch of `extra` that `set` and `unset` ask for on a record of this type, as
/// [`values`] reads it. The fields are only asked for when one is named.
pub async fn patch(
    client: &InventoryClient,
    entity: EntityType,
    set: &[String],
    unset: &[String],
) -> Result<Map<String, Value>, CliError> {
    if set.is_empty() && unset.is_empty() {
        return Ok(Map::new());
    }
    let definitions = client.list_fields(entity).await?;
    values(&definitions, set, unset)
}

/// A record's custom field values under a line that says so, starting with a break; nothing without
/// any.
pub fn lines(extra: &Map<String, Value>) -> String {
    let mut text = String::new();
    if !extra.is_empty() {
        text.push_str("\nfields:");
    }
    for (key, value) in extra {
        text.push_str(&format!("\n  {}: {}", escape_line(key), shown(value)));
    }
    text
}

/// A field's value as text on one line, a string without its quotes.
pub fn shown(value: &Value) -> String {
    match value {
        Value::String(string) => escape_line(string),
        other => escape_line(&other.to_string()),
    }
}

/// The merge patch of `extra` that `--set key=value` and `--unset key` ask for, each value read as
/// its field's type and `null` for a removed one.
///
/// Fails with `validation` for a field not among `definitions`, a value the field does not take,
/// and a key given twice. Only a field that takes several choices has `--set` once for each.
fn values(
    definitions: &[FieldDefinition],
    set: &[String],
    unset: &[String],
) -> Result<Map<String, Value>, CliError> {
    let mut patch = Map::new();
    for argument in set {
        let (key, text) = argument.split_once('=').ok_or_else(|| {
            CliError::validation(format!("--set takes key=value, not '{argument}'"))
        })?;
        let field = definitions
            .iter()
            .find(|definition| definition.key.as_str() == key)
            .map(|definition| &definition.field)
            .ok_or_else(|| ValidationError::UnknownField {
                key: key.to_owned(),
            })?;
        if !put(&mut patch, key, field, text) {
            return Err(CliError::validation(format!(
                "--set {key} is given more than once"
            )));
        }
    }
    for key in unset {
        if patch.get(key).is_some_and(|value| !value.is_null()) {
            return Err(CliError::validation(format!(
                "'{key}' is given to both --set and --unset"
            )));
        }
        patch.insert(key.clone(), Value::Null);
    }
    check_extra_patch(definitions, &patch)?;
    Ok(patch)
}

/// `texts`, read as `--set` reads them, as the default value of `field`; `None` without any.
pub fn default_value(field: &FieldDraft, texts: &[String]) -> Result<Option<Value>, CliError> {
    const KEY: &str = "default";
    let mut read = Map::new();
    for text in texts {
        if !put(&mut read, KEY, field, text) {
            return Err(CliError::validation(
                "--default-value is given more than once",
            ));
        }
    }
    Ok(read.remove(KEY))
}

/// Puts `text`, read as a value of `field`, under `key`, adding to the list there for a field that
/// takes several choices. `false`, with nothing changed, when the key has its one value already.
fn put(values: &mut Map<String, Value>, key: &str, field: &FieldDraft, text: &str) -> bool {
    let takes_several = field.multi_choice;
    let value = typed(field.field_type, text);
    match values.get_mut(key) {
        Some(Value::Array(picked)) if takes_several => picked.push(value),
        Some(_) => return false,
        None if takes_several => {
            values.insert(key.to_owned(), Value::Array(vec![value]));
        }
        None => {
            values.insert(key.to_owned(), value);
        }
    }
    true
}

/// `text` as a value of `field_type`, or as a string when it cannot be one, which the check of the
/// patch then refuses for any type that needs more.
fn typed(field_type: FieldType, text: &str) -> Value {
    let read = match field_type {
        FieldType::Integer => text.parse::<i64>().ok().map(Value::from),
        // `from_f64` is `None` for infinity and NaN.
        FieldType::Float => text
            .parse()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        FieldType::Boolean => text.parse::<bool>().ok().map(Value::Bool),
        _ => None,
    };
    read.unwrap_or_else(|| Value::String(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use prince_inventory_core::FieldKey;
    use serde_json::json;

    use super::*;

    /// One field of each type, named after it, and `tags`, which takes several choices.
    fn definitions() -> Vec<FieldDefinition> {
        let field = |key: &str, field_type| FieldDefinition {
            entity_type: EntityType::Item,
            key: FieldKey::parse(key).unwrap(),
            field: FieldDraft::new(key, field_type),
        };
        let choice = |key, multi_choice| {
            let mut definition = field(key, FieldType::Choice);
            definition.field.choices = vec!["red".to_owned(), "blue".to_owned()];
            definition.field.multi_choice = multi_choice;
            definition
        };
        vec![
            field("text", FieldType::Text),
            field("integer", FieldType::Integer),
            field("float", FieldType::Float),
            field("boolean", FieldType::Boolean),
            field("date", FieldType::Date),
            field("url", FieldType::Url),
            choice("choice", false),
            choice("tags", true),
        ]
    }

    fn patch(set: &[&str], unset: &[&str]) -> Result<Value, String> {
        let owned = |list: &[&str]| list.iter().map(|&s| s.to_owned()).collect::<Vec<_>>();
        values(&definitions(), &owned(set), &owned(unset))
            .map(Value::Object)
            .map_err(|error| {
                assert_eq!((error.exit, error.code.as_str()), (2, "validation"));
                error.detail
            })
    }

    #[test]
    fn each_type_reads_its_values_and_refuses_others() {
        for (set, value, refused) in [
            ("text=12", json!("12"), "text= "),
            ("integer=-12", json!(-12), "integer=1.5"),
            ("float=2.5", json!(2.5), "float=inf"),
            ("boolean=false", json!(false), "boolean=no"),
            ("date=2026-01-31", json!("2026-01-31"), "date=2026-02-30"),
            (
                "url=https://a.example",
                json!("https://a.example"),
                "url=a.example",
            ),
            ("choice=red", json!("red"), "choice=green"),
            ("tags=red", json!(["red"]), "tags=green"),
        ] {
            let key = set.split_once('=').unwrap().0;

            assert_eq!(patch(&[set], &[]), Ok(json!({ key: value })), "{set}");
            assert!(patch(&[refused], &[]).is_err(), "{refused}");
        }
        assert!(patch(&["float=NaN"], &[]).is_err());
        assert!(patch(&["text"], &[]).is_err());
    }

    #[test]
    fn a_value_keeps_its_equals_signs() {
        assert_eq!(patch(&["text=a=b="], &[]), Ok(json!({"text": "a=b="})));
    }

    #[test]
    fn several_choices_become_a_list() {
        let both = patch(&["tags=blue", "integer=1", "tags=red"], &[]);

        assert_eq!(both, Ok(json!({"tags": ["blue", "red"], "integer": 1})));
    }

    #[test]
    fn a_repeated_single_value_is_refused() {
        for set in [["choice=red", "choice=blue"], ["text=a", "text=a"]] {
            let detail = patch(&set, &[]).unwrap_err();

            assert!(detail.contains("more than once"), "{detail}");
        }
    }

    #[test]
    fn a_key_cannot_be_set_and_unset() {
        let detail = patch(&["tags=red"], &["tags"]).unwrap_err();

        assert!(detail.contains("both"), "{detail}");
        assert_eq!(patch(&[], &["text", "text"]), Ok(json!({"text": null})));
    }

    #[test]
    fn an_unknown_field_is_refused() {
        for result in [
            patch(&["colour=red"], &[]),
            patch(&["colour=red", "colour=blue"], &[]),
            patch(&[], &["colour"]),
        ] {
            assert_eq!(result, Err("there is no field 'colour'".to_owned()));
        }
    }
}
