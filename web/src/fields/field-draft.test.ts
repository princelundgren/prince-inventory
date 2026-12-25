import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import {
  canEdit,
  definitionForm,
  EMPTY_DEFINITION,
  readDefinition,
  suggestedKey,
} from './field-draft';

const plain: FieldDefinition = {
  entity_type: 'item',
  key: 'k',
  name: 'K',
  field_type: 'text',
  unit: null,
  default_value: null,
  choices: [],
  multi_choice: false,
  sort_order: 3,
};
const ports = { field_type: 'choice', choices: ['USB', 'HDMI, mini'] } as const;

test.each<Partial<FieldDefinition>>([
  { default_value: 'new' },
  { field_type: 'integer', unit: 'V', default_value: 0 },
  { field_type: 'float', default_value: 1.5 },
  { field_type: 'float', default_value: 1e300 },
  { field_type: 'boolean', default_value: false },
  { ...ports, choices: [...ports.choices], default_value: 'HDMI, mini' },
  { ...ports, choices: [...ports.choices], multi_choice: true, default_value: ['USB'] },
])('sends back a definition that was not changed: %o', (changed) => {
  const { entity_type, key, sort_order, ...draft } = { ...plain, ...changed };

  const read = readDefinition(definitionForm({ entity_type, key, sort_order, ...draft }));

  expect(read).toEqual({ draft, problem: undefined });
});

test('leaves out what the type does not take', () => {
  const form = { ...EMPTY_DEFINITION, name: 'N', unit: 'kg', choices: 'a', isMulti: true };

  expect(readDefinition(form).draft).toMatchObject({ unit: null, choices: [], multi_choice: false });
});

test('reads one choice from each line and drops a default that is no longer one', () => {
  const form = { ...EMPTY_DEFINITION, type: 'choice' as const, choices: ' a \n\nb\na', defaultText: 'c' };

  expect(readDefinition(form).draft).toMatchObject({ choices: ['a', 'b'], default_value: null });
});

test('says what is wrong with a default', () => {
  const form = { ...EMPTY_DEFINITION, type: 'integer' as const, defaultText: 'x' };

  expect(readDefinition(form).problem).toBe('Type a whole number.');
});

test('does not edit what the form would change', () => {
  expect(canEdit({ ...plain, field_type: 'integer', default_value: 2 ** 53 - 1 })).toBe(true);
  expect(canEdit({ ...plain, field_type: 'integer', default_value: 2 ** 53 })).toBe(false);
  expect(canEdit({ ...plain, field_type: 'float', default_value: 1e300 })).toBe(true);
  expect(canEdit({ ...plain, sort_order: 2 ** 53 })).toBe(false);
  expect(canEdit({ ...plain, field_type: 'choice', choices: ['a', 'b'] })).toBe(true);
  for (const choice of ['a\nb', 'a\rb', '\ufeffa']) {
    expect(canEdit({ ...plain, field_type: 'choice', choices: [choice] })).toBe(false);
  }
});

test.each([
  ['Serial number', 'serial_number'],
  [' Längd (cm) ', 'langd_cm'],
  ['重さ', ''],
  [`${'a'.repeat(63)} b`, 'a'.repeat(63)],
])('suggests a key for %s', (name, key) => {
  expect(suggestedKey(name)).toBe(key);
});
