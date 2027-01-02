import type { FieldDefinition, ItemExtra } from '../api/generated/model';
import { TODAY } from './field-form';

/** How the value of a custom field is shown. */
export type ShownValue =
  | { kind: 'text'; text: string }
  | { kind: 'link'; url: string }
  | { kind: 'choices'; choices: string[] };

export interface ShownField {
  key: string;
  name: string;
  value: ShownValue;
}

/** The fields that have a value, in the order of their definitions. */
export function shownFields(extra: ItemExtra, definitions: FieldDefinition[]): ShownField[] {
  return definitions
    .filter(({ key }) => Object.hasOwn(extra, key))
    .map((definition) => ({
      key: definition.key,
      name: definition.name,
      value: shownValue(extra[definition.key], definition),
    }));
}

/** The name of a field's control: the field's name, with its unit. */
export function fieldLabel({ name, unit }: FieldDefinition): string {
  return unit === null ? name : `${name} (${unit})`;
}

/** The value on one line. */
export function valueText(value: unknown, definition: FieldDefinition): string {
  const shown = shownValue(value, definition);
  switch (shown.kind) {
    case 'text':
      return shown.text;
    case 'link':
      return shown.url;
    case 'choices':
      return shown.choices.join(', ');
  }
}

function shownValue(value: unknown, { field_type, unit }: FieldDefinition): ShownValue {
  switch (field_type) {
    case 'boolean':
      return { kind: 'text', text: value === true ? 'Yes' : 'No' };
    case 'integer':
    case 'float':
      return { kind: 'text', text: unit === null ? String(value) : `${String(value)} ${unit}` };
    case 'url':
      return { kind: 'link', url: String(value) };
    case 'choice':
      return { kind: 'choices', choices: [value].flat().map(String) };
    case 'date':
      // Only a default can be `today`.
      return { kind: 'text', text: value === TODAY ? 'today’s date' : String(value) };
    case 'text':
      return { kind: 'text', text: String(value) };
  }
}
