use serde::{Deserialize, Serialize};

use crate::{EntityType, FieldDefinition, FieldDraft, FieldKey, FieldType};

/// A starter set of item fields.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldPreset {
    Purchases,
    Product,
    Hardware,
    Consumables,
}

/// Which preset to apply. Read from JSON, an unknown member is refused.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetRequest {
    pub preset: FieldPreset,
}

impl FieldPreset {
    /// The preset's definitions in display order, `sort_order` counting from zero.
    pub fn fields(self) -> Vec<FieldDefinition> {
        use FieldType::{Boolean, Date, Float, Integer, Text, Url};
        let fields = match self {
            Self::Purchases => vec![
                field("purchase_date", "Purchase date", Date),
                field("purchase_price", "Purchase price", Float),
                field("vendor", "Vendor", Text),
                field("order_number", "Order number", Text),
                field("purchase_url", "Purchase URL", Url),
                field("warranty_until", "Warranty until", Date),
            ],
            Self::Product => vec![
                field("manufacturer", "Manufacturer", Text),
                field("model", "Model", Text),
                field("serial_number", "Serial number", Text),
                field("product_url", "Product page", Url),
                field("manual_url", "Manual", Url),
            ],
            Self::Hardware => {
                let mut memory = field("memory", "Memory", Float);
                memory.1.unit = Some("GB".to_owned());
                let architecture = choice(
                    "architecture",
                    "Architecture",
                    &["arm64", "armv7", "armv6", "x86_64", "riscv64", "xtensa"],
                );
                let mut connectivity = choice(
                    "connectivity",
                    "Connectivity",
                    &["Ethernet", "Wi-Fi", "Bluetooth", "Zigbee", "Thread", "LoRa"],
                );
                connectivity.1.multi_choice = true;
                vec![architecture, memory, connectivity]
            }
            Self::Consumables => vec![
                field("expiry_date", "Expiry date", Date),
                field("opened", "Opened", Boolean),
                field("pack_size", "Pack size", Integer),
                field("minimum_quantity", "Minimum quantity", Integer),
            ],
        };
        (0..)
            .zip(fields)
            .map(|(sort_order, (key, mut field))| {
                field.sort_order = sort_order;
                FieldDefinition {
                    entity_type: EntityType::Item,
                    key,
                    field,
                }
            })
            .collect()
    }
}

fn field(key: &str, name: &str, field_type: FieldType) -> (FieldKey, FieldDraft) {
    let key = FieldKey::parse(key).expect("preset keys are valid");
    (key, FieldDraft::new(name, field_type))
}

fn choice(key: &str, name: &str, choices: &[&str]) -> (FieldKey, FieldDraft) {
    let (key, mut draft) = field(key, name, FieldType::Choice);
    draft.choices = choices.iter().map(|&choice| choice.to_owned()).collect();
    (key, draft)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn preset_fields_are_valid_and_share_no_key() {
        let mut keys = HashSet::new();
        for preset in [
            FieldPreset::Purchases,
            FieldPreset::Product,
            FieldPreset::Hardware,
            FieldPreset::Consumables,
        ] {
            for definition in preset.fields() {
                assert_eq!(definition.field.validate().as_ref(), Ok(&definition.field));
                assert!(keys.insert(definition.key.clone()), "{definition:?}");
            }
        }
    }

    #[test]
    fn presets_have_a_stable_json_form() {
        for (preset, json) in [
            (FieldPreset::Purchases, "\"purchases\""),
            (FieldPreset::Product, "\"product\""),
            (FieldPreset::Hardware, "\"hardware\""),
            (FieldPreset::Consumables, "\"consumables\""),
        ] {
            assert_eq!(serde_json::to_string(&preset).unwrap(), json);
            assert_eq!(serde_json::from_str::<FieldPreset>(json).unwrap(), preset);
        }
    }
}
