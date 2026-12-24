import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import { filterConfig, tokensOf, withTokens } from './filter-tokens';
import { listAddress, readFilter } from './item-filter';

function field(key: string, rest: Partial<FieldDefinition>): FieldDefinition {
  return {
    entity_type: 'item',
    key,
    name: key,
    field_type: 'text',
    unit: null,
    default_value: null,
    choices: [],
    multi_choice: false,
    sort_order: 0,
    ...rest,
  };
}

const config = filterConfig(
  [
    { id: 1, name: 'tools' },
    { id: 2, name: 'red' },
  ],
  [
    field('tag', {}),
    field('voltage', { field_type: 'integer', unit: 'V' }),
    field('spare', { field_type: 'boolean' }),
    field('radio', { field_type: 'choice', choices: ['Wi-Fi', 'LoRa'], multi_choice: true }),
  ],
);

const read = (query: string) => readFilter(new URLSearchParams(query));

test.each([
  'tag=1&tag=2',
  'archived=include',
  'archived=only',
  'field=tag%3Da%3Db',
  'field=voltage%3D9007199254740993',
  'field=spare%3Dfalse',
  'field=radio%3DWi-Fi&field=radio%3DLoRa',
])('the bar shows %s and gives it back', (query) => {
  const filter = read(query);

  const tokens = tokensOf(filter, config);

  expect(tokens).toHaveLength(query.split('&').length);
  expect(listAddress(withTokens({}, tokens))).toBe(`/?${query}`);
});

test('a field says its unit, or how to type a date', () => {
  const { fields } = filterConfig([], [
    field('voltage', { field_type: 'integer', unit: 'V' }),
    field('bought', { field_type: 'date' }),
    field('note', {}),
  ]);

  const descriptions = fields.map(({ key, description }) => [key, description]);

  expect(descriptions.slice(-3)).toEqual([
    ['custom:voltage', 'V'],
    ['custom:bought', 'YYYY-MM-DD'],
    ['custom:note', undefined],
  ]);
});

test('a change in the bar keeps the search and the location, and starts at the first page', () => {
  const filter = read('q=drill&location=3&nested=true&tag=1&offset=50');

  expect(listAddress(withTokens(filter, []))).toBe('/?q=drill&location=3&nested=true');
});

test('the archived filter added last counts', () => {
  const [include, only] = ['include', 'only'].flatMap((archived) =>
    tokensOf(read(`archived=${archived}`), config),
  );

  expect(withTokens({}, [include!, only!]).archived).toBe('only');
});

test.each(['tag=9', 'field=gone%3D1', 'field=radio%3DZigbee', 'field=voltage'])(
  'leaves out %s, which the server refuses',
  (query) => {
    expect(tokensOf(read(query), config)).toEqual([]);
  },
);
