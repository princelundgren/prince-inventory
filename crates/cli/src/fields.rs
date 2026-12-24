use clap::{Subcommand, ValueEnum};
use prince_inventory_core::{EntityType, FieldDefinition, FieldPreset, PresetRequest};

use crate::context::{Context, PlannedWrite};
use crate::error::CliError;
use crate::extra;
use crate::output::escape_line;

#[derive(Debug, Subcommand)]
pub enum FieldCommand {
    /// List the custom fields, of items and then of locations
    List {
        /// Only the fields of items, or of locations
        entity: Option<Entity>,
    },
    /// Add a ready-made set of item fields
    Preset { preset: Preset },
}

/// What has a custom field.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Entity {
    Item,
    Location,
}

impl From<Entity> for EntityType {
    fn from(entity: Entity) -> Self {
        match entity {
            Entity::Item => Self::Item,
            Entity::Location => Self::Location,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Preset {
    Purchases,
    Hardware,
    Consumables,
}

impl From<Preset> for FieldPreset {
    fn from(preset: Preset) -> Self {
        match preset {
            Preset::Purchases => Self::Purchases,
            Preset::Hardware => Self::Hardware,
            Preset::Consumables => Self::Consumables,
        }
    }
}

pub async fn run(context: &Context, command: FieldCommand) -> Result<(), CliError> {
    match command {
        FieldCommand::List { entity } => list(context, entity.map(EntityType::from)).await,
        FieldCommand::Preset { preset } => apply_preset(context, preset.into()).await,
    }
}

async fn list(context: &Context, entity: Option<EntityType>) -> Result<(), CliError> {
    let entities = match entity {
        Some(entity) => vec![entity],
        None => vec![EntityType::Item, EntityType::Location],
    };
    let mut fields = Vec::new();
    for entity in entities {
        fields.extend(context.client.list_fields(entity).await?);
    }
    context.answer(&fields, &lines(&fields))
}

async fn apply_preset(context: &Context, preset: FieldPreset) -> Result<(), CliError> {
    if context.dry_run {
        let write =
            PlannedWrite::new("POST", "fields/presets").with_body(&PresetRequest { preset });
        return context.print_plan(&[write]);
    }
    let fields = context.client.apply_field_preset(preset).await?;
    context.answer(&fields, &lines(&fields))
}

fn lines(fields: &[FieldDefinition]) -> String {
    let lines: Vec<String> = fields.iter().map(line).collect();
    lines.join("\n")
}

/// The field on one line: what has it, its key and name, and in brackets what it takes.
fn line(definition: &FieldDefinition) -> String {
    let field = &definition.field;
    let mut takes = vec![field.field_type.as_str().to_owned()];
    if let Some(unit) = &field.unit {
        takes.push(format!("unit {}", escape_line(unit)));
    }
    if !field.choices.is_empty() {
        let choices: Vec<String> = field.choices.iter().map(|c| escape_line(c)).collect();
        takes.push(format!("choices {}", choices.join(" | ")));
    }
    if field.multi_choice {
        takes.push("several at once".to_owned());
    }
    if let Some(default) = &field.default_value {
        takes.push(format!("default {}", extra::shown(default)));
    }
    format!(
        "{} {}: {} ({})",
        definition.entity_type.as_str(),
        escape_line(definition.key.as_str()),
        escape_line(&field.name),
        takes.join(", ")
    )
}
