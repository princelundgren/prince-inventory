//! How a tool takes its arguments and writes its answer.

use std::borrow::Cow;

use axum::http::StatusCode;
use prince_inventory_core::json_text;
use rmcp::model::{ContentBlock, IntoContents};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use super::super::problem::ApiError;

/// The arguments of a tool, or why they are not the ones it takes. Refused by the tool itself, so
/// that the model is told in the same escaped form as any other failure.
pub(super) struct Args<T>(Result<T, String>);

impl<T> Args<T> {
    pub(super) fn read(self) -> Result<T, ApiError> {
        self.0
            .map_err(|detail| ApiError::rejected(StatusCode::UNPROCESSABLE_ENTITY, detail))
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Args<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(Self(
            serde_json::from_value(value).map_err(|error| error.to_string()),
        ))
    }
}

impl<T: JsonSchema> JsonSchema for Args<T> {
    fn schema_name() -> Cow<'static, str> {
        T::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        T::json_schema(generator)
    }
}

/// The data a tool answers, as JSON text with hidden characters escaped. Never as structured
/// content too, where they would arrive unescaped.
pub(super) struct Reply<T>(pub(super) T);

impl<T: Serialize> IntoContents for Reply<T> {
    fn into_contents(self) -> Vec<ContentBlock> {
        vec![ContentBlock::text(json_text(&self.0))]
    }
}

impl IntoContents for ApiError {
    fn into_contents(self) -> Vec<ContentBlock> {
        let (code, message) = self.into_code_and_detail();
        Reply(json!({"code": code, "message": message})).into_contents()
    }
}

/// What a tool returns; an error is marked as one in the result.
pub(super) type Answer<T> = Result<Reply<T>, ApiError>;
