import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import { fieldLabel, shownFields, valueText } from './field-values';

function field(key: string, rest: Partial<FieldDefinition>): FieldDefinition {
  return {
    entity_type: 'item',
    key,
    name: key.toUpperCase(),
    field_type: 'text',
    unit: null,
    default_value: null,
    choices: [],
    multi_choice: false,
    sort_order: 0,
    ...rest,
  };
}

test.each<[Partial<FieldDefinition>, unknown, object]>([
  [{ field_type: 'text' }, 'M4 thread', { kind: 'text', text: 'M4 thread' }],
  [{ field_type: 'integer' }, 0, { kind: 'text', text: '0' }],
  [{ field_type: 'float', unit: 'kg' }, 2.5, { kind: 'text', text: '2.5 kg' }],
  [{ field_type: 'boolean' }, true, { kind: 'text', text: 'Yes' }],
  [{ field_type: 'boolean' }, false, { kind: 'text', text: 'No' }],
  [{ field_type: 'date' }, '2026-01-31', { kind: 'text', text: '2026-01-31' }],
  [{ field_type: 'url' }, 'https://a.example/', { kind: 'link', url: 'https://a.example/' }],
  [{ field_type: 'choice' }, 'LoRa', { kind: 'choices', choices: ['LoRa'] }],
  [{ field_type: 'choice' }, ['Wi-Fi', 'LoRa'], { kind: 'choices', choices: ['Wi-Fi', 'LoRa'] }],
])('shows a field of %o with the value %o', (definition, value, shown) => {
  expect(shownFields({ a: value }, [field('a', definition)])).toEqual([
    { key: 'a', name: 'A', value: shown },
  ]);
});

test('keeps the order of the definitions and leaves out fields without a value', () => {
  const definitions = [field('b', {}), field('missing', {}), field('a', {})];

  const shown = shownFields({ a: '1', b: '2' }, definitions);

  expect(shown.map(({ key }) => key)).toEqual(['b', 'a']);
});

test('leaves out a field without a value whose key is a property of every object', () => {
  expect(shownFields({}, [field('constructor', {})])).toEqual([]);
});

test.each<[Partial<FieldDefinition>, unknown, string]>([
  [{ field_type: 'boolean' }, false, 'No'],
  [{ field_type: 'integer', unit: 'V' }, 12, '12 V'],
  [{ field_type: 'url' }, 'https://a.example/', 'https://a.example/'],
  [{ field_type: 'choice', multi_choice: true }, ['Wi-Fi', 'LoRa'], 'Wi-Fi, LoRa'],
])('writes a value of %o on one line', (definition, value, text) => {
  expect(valueText(value, field('a', definition))).toBe(text);
});

test('labels a field with its unit if it has one', () => {
  expect(fieldLabel(field('a', { name: 'Maker' }))).toBe('Maker');
  expect(fieldLabel(field('a', { name: 'Voltage', unit: 'V' }))).toBe('Voltage (V)');
});

test('words a date default of today, and leaves a text saying today', () => {
  expect(valueText('today', field('a', { field_type: 'date' }))).toBe('today’s date');
  expect(valueText('today', field('a', { field_type: 'text' }))).toBe('today');
});
