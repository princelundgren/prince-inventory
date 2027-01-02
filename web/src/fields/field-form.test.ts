import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import { fieldChanges, fieldTexts, newRecordTexts } from './field-form';

function field(rest: Partial<FieldDefinition>): FieldDefinition {
  return {
    entity_type: 'item',
    key: 'field',
    name: 'Field',
    field_type: 'text',
    unit: null,
    default_value: null,
    choices: [],
    multi_choice: false,
    sort_order: 0,
    ...rest,
  };
}

const list = field({ field_type: 'choice', multi_choice: true });

test.each<[Partial<FieldDefinition>, unknown, string | string[]]>([
  [{ field_type: 'text' }, 'a\nb', 'a\nb'],
  [{ field_type: 'integer' }, 0, '0'],
  [{ field_type: 'float' }, 1.5, '1.5'],
  [{ field_type: 'boolean' }, true, 'true'],
  [{ field_type: 'boolean' }, false, 'false'],
  [{ field_type: 'date' }, '2026-12-25', '2026-12-25'],
  [{ field_type: 'url' }, 'https://example.com/', 'https://example.com/'],
  [{ field_type: 'choice' }, 'A', 'A'],
  [list, ['A', 'B'], ['A', 'B']],
])('shows a value of %o and reads the same back', (rest, value, text) => {
  const definitions = [field(rest)];

  expect(fieldTexts({ field: value }, definitions)).toEqual({ field: text });
  expect(fieldChanges({}, { field: text }, definitions)).toEqual({
    values: { field: value },
    problems: new Map(),
  });
});

test('has an empty control for a field without a value, also one named like an object method', () => {
  const definitions = [field({ key: 'constructor' }), { ...list, key: 'list' }];

  const texts = fieldTexts({}, definitions);

  expect(texts).toEqual({ constructor: '', list: [] });
  expect(fieldChanges({}, texts, definitions).values).toEqual({});
});

test('sends a field whose key is __proto__', () => {
  const definitions = [field({ key: '__proto__' })];
  const { values } = fieldChanges({}, Object.fromEntries([['__proto__', 'new']]), definitions);

  expect(JSON.stringify(values)).toBe('{"__proto__":"new"}');
});

test.each([
  [field({}), 'old', ''],
  [list, ['A'], []],
])('removes the value of a control that was emptied', (definition, before, after) => {
  expect(fieldChanges({ field: before }, { field: after }, [definition]).values).toEqual({
    field: null,
  });
});

test('leaves out what was not changed, a number the browser rounds included', () => {
  const definitions = [field({ field_type: 'integer' }), { ...list, key: 'list' }];
  const before = fieldTexts({ field: 9007199254740993, list: ['A'] }, definitions);

  expect(fieldChanges(before, { ...before, list: ['A'] }, definitions)).toEqual({
    values: {},
    problems: new Map(),
  });
});

test.each([
  ['integer', '1.5', 'Type a whole number.'],
  ['integer', '9007199254740992', 'Type a number from -9007199254740991 to 9007199254740991.'],
  ['float', '9007199254740993', 'Type a number from -9007199254740991 to 9007199254740991.'],
  ['float', '1,5', 'Type a number, such as 1.5.'],
  ['float', '1e999', 'Type a number, such as 1.5.'],
  ['float', '0x10', 'Type a number, such as 1.5.'],
] as const)('refuses for %s the text %s', (field_type, text, problem) => {
  expect(fieldChanges({}, { field: text }, [field({ field_type })])).toEqual({
    values: {},
    problems: new Map([['field', problem]]),
  });
});

test.each([
  ['integer', ' -9007199254740991 ', -9007199254740991],
  ['float', '-.5e1', -5],
  ['url', ' https://example.com ', 'https://example.com'],
] as const)('reads for %s the text %o', (field_type, text, value) => {
  expect(fieldChanges({}, { field: text }, [field({ field_type })]).values).toEqual({ field: value });
});

test('starts a new record with today’s local date only in a date field defaulting to it', () => {
  const definitions = [
    field({ key: 'bought', field_type: 'date', default_value: 'today' }),
    field({ key: 'fixed', field_type: 'date', default_value: '2026-03-04' }),
    field({ key: 'note', default_value: 'today' }),
  ];

  const texts = newRecordTexts(definitions, new Date(2027, 0, 5, 23, 30));

  expect(texts).toEqual({ bought: '2027-01-05', fixed: '', note: '' });
});
