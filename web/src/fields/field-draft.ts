import type { FieldDefinition, FieldDraft, FieldType } from '../api/generated/model';
import { fieldChanges, fieldTexts } from './field-form';

const MAX_KEY_LENGTH = 64;

/** What the form for the definition of a custom field holds. */
export interface DefinitionForm {
  name: string;
  type: FieldType;
  unit: string;
  /** One choice on each line. */
  choices: string;
  isMulti: boolean;
  defaultText: string | string[];
}

export const EMPTY_DEFINITION: DefinitionForm = {
  name: '',
  type: 'text',
  unit: '',
  choices: '',
  isMulti: false,
  defaultText: '',
};

export function definitionForm(field: FieldDefinition): DefinitionForm {
  const { key, default_value } = field;
  const extra = default_value === null ? {} : { [key]: default_value };
  return {
    name: field.name,
    type: field.field_type,
    unit: field.unit ?? '',
    choices: field.choices.join('\n'),
    isMulti: field.multi_choice,
    defaultText: fieldTexts(extra, [field])[key] ?? '',
  };
}

/** Whether the form can hold the definition without changing it. */
export function canEdit(field: FieldDefinition): boolean {
  const { draft } = readDefinition(definitionForm(field));
  const names = Object.keys(draft) as (keyof typeof draft)[];
  return (
    // A larger one was rounded when the answer was read.
    Number.isSafeInteger(field.sort_order) &&
    names.every((name) => JSON.stringify(draft[name]) === JSON.stringify(field[name]))
  );
}

export function hasUnit(type: FieldType): boolean {
  return type === 'integer' || type === 'float';
}

/** The definition the form describes, to show and read its default as the value of a field. */
export function defaultField(form: DefinitionForm, name: string): FieldDefinition {
  const isChoice = form.type === 'choice';
  return {
    entity_type: 'item',
    key: 'default',
    name,
    field_type: form.type,
    unit: hasUnit(form.type) && form.unit.trim() !== '' ? form.unit.trim() : null,
    default_value: null,
    choices: isChoice ? readChoices(form.choices) : [],
    multi_choice: isChoice && form.isMulti,
    sort_order: 0,
  };
}

/** The default as its control holds it, without choices that are no longer offered. */
export function defaultText(
  { defaultText }: DefinitionForm,
  { field_type, choices, multi_choice }: FieldDefinition,
): string | string[] {
  if (field_type !== 'choice') {
    return defaultText;
  }
  const picked = [defaultText].flat().filter((choice) => choices.includes(choice));
  return multi_choice ? picked : (picked[0] ?? '');
}

export interface ReadDefinition {
  draft: FieldDraft;
  /** What is wrong with the default. */
  problem: string | undefined;
}

export function readDefinition(form: DefinitionForm): ReadDefinition {
  const field = defaultField(form, form.name);
  const { key, name, field_type, unit, choices, multi_choice } = field;
  const { values, problems } = fieldChanges({}, { [key]: defaultText(form, field) }, [field]);
  return {
    draft: { name, field_type, unit, choices, multi_choice, default_value: values[key] ?? null },
    problem: problems.get(key),
  };
}

function readChoices(text: string): string[] {
  const lines = text.split(/\r\n?|\n/).map((line) => line.trim());
  return [...new Set(lines.filter((line) => line !== ''))];
}

/** A key the server takes, made from the name; empty if the name has no letter or digit for it. */
export function suggestedKey(name: string): string {
  return name
    .normalize('NFKD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_/, '')
    .slice(0, MAX_KEY_LENGTH)
    .replace(/_$/, '');
}
