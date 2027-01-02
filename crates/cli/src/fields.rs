use clap::{ArgAction, Args, Subcommand, ValueEnum};
use prince_inventory_core::{
    EntityType, FieldDefinition, FieldDeleteMode, FieldDraft, FieldKey, FieldPreset, FieldType,
    PresetRequest,
};
use serde_json::json;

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
    /// Add a custom field under a new key
    Add(AddArgs),
    /// Change a custom field, but never its key or type
    Edit(EditArgs),
    /// Delete a custom field
    Delete {
        entity: Entity,
        /// The key it was added under
        key: String,
        /// Delete it also when records have a value for it, removing the values
        #[arg(long)]
        discard_values: bool,
    },
    /// Add a ready-made set of item fields
    Preset { preset: Preset },
}

#[derive(Debug, Args)]
pub struct AddArgs {
    entity: Entity,

    /// Lowercase letters, digits and underscores
    key: String,

    #[arg(long)]
    name: String,

    /// text, integer, float, boolean, date, url or choice
    #[arg(long, value_name = "TYPE", value_parser = FieldType::parse)]
    field_type: FieldType,

    #[command(flatten)]
    options: FieldOptions,
}

#[derive(Debug, Args)]
pub struct EditArgs {
    entity: Entity,

    /// The key it was added under
    key: String,

    #[arg(long)]
    name: Option<String>,

    /// Remove the unit
    #[arg(long, conflicts_with = "unit")]
    no_unit: bool,

    /// Remove the default value
    #[arg(long, conflicts_with = "default_value")]
    no_default: bool,

    #[command(flatten)]
    options: FieldOptions,
}

/// The parts of a field that `add` and `edit` both set.
#[derive(Debug, Args)]
pub struct FieldOptions {
    /// What a number counts
    #[arg(long)]
    unit: Option<String>,

    /// A choice the field offers, once for each; on `edit` they replace the stored ones
    #[arg(long = "choice", value_name = "CHOICE")]
    choices: Vec<String>,

    /// Whether a record can have several of the choices
    #[arg(long, value_name = "BOOL", action = ArgAction::Set)]
    multi_choice: Option<bool>,

    /// What a new record gets; once for each choice of a field that takes several; `today` for a
    /// date field is the day, in UTC, that the record is created
    #[arg(long, value_name = "VALUE", allow_negative_numbers = true)]
    default_value: Vec<String>,

    /// Where the field stands among the others, smallest first; `add` without it puts it last
    #[arg(long, allow_negative_numbers = true)]
    sort_order: Option<i64>,
}

impl FieldOptions {
    fn is_empty(&self) -> bool {
        matches!(
            self,
            Self {
                unit: None,
                choices,
                multi_choice: None,
                default_value,
                sort_order: None,
            } if choices.is_empty() && default_value.is_empty()
        )
    }

    /// Changes in `draft` what the options give.
    fn apply(self, draft: &mut FieldDraft) -> Result<(), CliError> {
        if let Some(unit) = self.unit {
            draft.unit = Some(unit);
        }
        if !self.choices.is_empty() {
            draft.choices = self.choices;
        }
        if let Some(multi_choice) = self.multi_choice {
            draft.multi_choice = multi_choice;
        }
        if let Some(sort_order) = self.sort_order {
            draft.sort_order = sort_order;
        }
        // Last, as how a default is read depends on whether the field takes several choices.
        if let Some(default) = extra::default_value(draft, &self.default_value)? {
            draft.default_value = Some(default);
        }
        Ok(())
    }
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
    Product,
    Hardware,
    Consumables,
}

impl From<Preset> for FieldPreset {
    fn from(preset: Preset) -> Self {
        match preset {
            Preset::Purchases => Self::Purchases,
            Preset::Product => Self::Product,
            Preset::Hardware => Self::Hardware,
            Preset::Consumables => Self::Consumables,
        }
    }
}

pub async fn run(context: &Context, command: FieldCommand) -> Result<(), CliError> {
    match command {
        FieldCommand::List { entity } => list(context, entity.map(EntityType::from)).await,
        FieldCommand::Add(args) => add(context, args).await,
        FieldCommand::Edit(args) => edit(context, args).await,
        FieldCommand::Delete {
            entity,
            key,
            discard_values,
        } => {
            let mode = if discard_values {
                FieldDeleteMode::DiscardValues
            } else {
                FieldDeleteMode::RefuseIfUsed
            };
            delete(context, entity.into(), &FieldKey::parse(&key)?, mode).await
        }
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

async fn add(context: &Context, args: AddArgs) -> Result<(), CliError> {
    let entity = EntityType::from(args.entity);
    let key = FieldKey::parse(&args.key)?;
    let mut draft = FieldDraft::new(args.name, args.field_type);
    let is_placed = args.options.sort_order.is_some();
    args.options.apply(&mut draft)?;
    draft.validate()?;
    if !is_placed {
        draft.sort_order = after_last(&context.client.list_fields(entity).await?);
    }
    if context.dry_run {
        let write = PlannedWrite::new("POST", field_path(entity, &key)).with_body(&draft);
        return context.print_plan(&[write]);
    }
    let field = context.client.create_field(entity, &key, &draft).await?;
    context.answer(&field, &line(&field))
}

/// The `sort_order` that puts a new field after `fields`.
fn after_last(fields: &[FieldDefinition]) -> i64 {
    let last = fields.iter().map(|definition| definition.field.sort_order);
    last.fold(-1, i64::max).saturating_add(1)
}

async fn edit(context: &Context, args: EditArgs) -> Result<(), CliError> {
    if args.name.is_none() && !args.no_unit && !args.no_default && args.options.is_empty() {
        return Err(CliError::validation("nothing to change"));
    }
    let entity = EntityType::from(args.entity);
    let key = FieldKey::parse(&args.key)?;
    let mut draft = context.client.get_field(entity, &key).await?.field;
    if let Some(name) = args.name {
        draft.name = name;
    }
    if args.no_unit {
        draft.unit = None;
    }
    if args.no_default {
        draft.default_value = None;
    }
    args.options.apply(&mut draft)?;
    draft.validate()?;
    if context.dry_run {
        let write = PlannedWrite::new("PUT", field_path(entity, &key)).with_body(&draft);
        return context.print_plan(&[write]);
    }
    let field = context.client.update_field(entity, &key, &draft).await?;
    context.answer(&field, &line(&field))
}

async fn delete(
    context: &Context,
    entity: EntityType,
    key: &FieldKey,
    mode: FieldDeleteMode,
) -> Result<(), CliError> {
    context.client.get_field(entity, key).await?;
    if context.dry_run {
        return context.print_plan(&[planned_delete(entity, key, mode)]);
    }
    let values = match mode {
        FieldDeleteMode::RefuseIfUsed => "",
        FieldDeleteMode::DiscardValues => " and every value of it",
    };
    let (entity_name, key_name) = (entity.as_str(), key.as_str());
    context.confirm(&format!(
        "Delete the {entity_name} field '{key_name}'{values}?"
    ))?;
    let discarded = context.client.delete_field(entity, key, mode).await?;
    context.answer(
        &json!({ "deleted": key, "discarded": discarded }),
        &format!("deleted {entity_name} field {key_name} (values discarded: {discarded})"),
    )
}

/// The request the client sends for this deletion.
fn planned_delete(entity: EntityType, key: &FieldKey, mode: FieldDeleteMode) -> PlannedWrite {
    let mode = match mode {
        FieldDeleteMode::RefuseIfUsed => "refuse_if_used",
        FieldDeleteMode::DiscardValues => "discard_values",
    };
    let path = format!("{}?mode={mode}", field_path(entity, key));
    PlannedWrite::new("DELETE", path)
}

/// The field's path below `/api/v1/`.
fn field_path(entity: EntityType, key: &FieldKey) -> String {
    format!("fields/{}/{}", entity.as_str(), key.as_str())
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
