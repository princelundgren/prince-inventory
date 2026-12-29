import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import {
  createFieldValueSearchSource,
  filterConfig,
  SEARCH_FIELD_KEY,
  tokensOf,
  withLoadedTokens,
  withTokens,
} from './filter-tokens';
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

const brandSource = createFieldValueSearchSource(async () => [
  { value: 'ApexTools', count: 5 },
  { value: 'BrewLab', count: 3 },
  { value: 'Mini Apex', count: 1 },
]);

const config = filterConfig(
  [
    { id: 1, name: 'tools' },
    { id: 2, name: 'red' },
  ],
  [
    field('tag', {}),
    field('brand', { name: 'Brand' }),
    field('voltage', { field_type: 'integer', unit: 'V' }),
    field('spare', { field_type: 'boolean' }),
    field('radio', { field_type: 'choice', choices: ['Wi-Fi', 'LoRa'], multi_choice: true }),
  ],
  { brand: brandSource },
);

const read = (query: string) => readFilter(new URLSearchParams(query));

test('configures contentSearchFieldKey and enables value-only matches on facet types', () => {
  expect(config.contentSearchFieldKey).toBe(SEARCH_FIELD_KEY);
  const byKey = new Map(config.fields.map((f) => [f.key, f]));

  expect(byKey.get(SEARCH_FIELD_KEY)?.operators[0]?.isValueOnlyMatchAllowed).toBe(false);
  expect(byKey.get('tag')?.operators[0]?.isValueOnlyMatchAllowed).toBe(true);
  expect(byKey.get('archived')?.operators[0]?.isValueOnlyMatchAllowed).toBe(false);
  expect(byKey.get('custom:brand')?.operators[0]?.isValueOnlyMatchAllowed).toBe(true);
  expect(byKey.get('custom:radio')?.operators[0]?.isValueOnlyMatchAllowed).toBe(true);
  expect(byKey.get('custom:spare')?.operators[0]?.isValueOnlyMatchAllowed).toBe(true);
  expect(byKey.get('custom:voltage')?.operators[0]?.isValueOnlyMatchAllowed).toBe(false);
  // Text field without a searchSource does not spam free-text rows
  expect(byKey.get('custom:tag')?.operators[0]?.isValueOnlyMatchAllowed).toBe(false);
});

test.each([
  ['q=drill', 1, '/?q=drill'],
  ['tag=1', 1, '/?tag=1'],
  ['tag=1&tag=2&tag_mode=any', 1, '/?tag=1&tag=2&tag_mode=any'],
  ['archived=include', 1, '/?archived=include'],
  ['archived=only', 1, '/?archived=only'],
  ['field=tag%3Da%3Db', 1, '/?field=tag%3Da%3Db'],
  ['field=voltage%3D9007199254740993', 1, '/?field=voltage%3D9007199254740993'],
  ['field=spare%3Dfalse', 1, '/?field=spare%3Dfalse'],
  ['field=radio%3DWi-Fi&field=radio%3DLoRa', 1, '/?field=radio%3DWi-Fi&field=radio%3DLoRa'],
  ['q=drill&field=brand%3DApexTools&field=brand%3DBrewLab', 2, '/?q=drill&field=brand%3DApexTools&field=brand%3DBrewLab'],
])('the bar shows %s as %i token(s) and round-trips to %s', (query, count, expected) => {
  const filter = read(query);

  const tokens = tokensOf(filter, config);

  expect(tokens).toHaveLength(count);
  expect(listAddress(withTokens(filter, tokens))).toBe(expected);
});

test('adding multiple tags in the bar sets tag_mode=any, and removing down to one clears it', () => {
  const twoTags = withTokens({}, [
    { field: 'tag', operator: 'is', value: { type: 'enum_list', value: ['1'] } },
    { field: 'tag', operator: 'is', value: { type: 'enum_list', value: ['2'] } },
  ]);
  expect(listAddress(twoTags)).toBe('/?tag=1&tag=2&tag_mode=any');

  const oneTag = withTokens(twoTags, [
    { field: 'tag', operator: 'is', value: { type: 'enum_list', value: ['1'] } },
  ]);
  expect(listAddress(oneTag)).toBe('/?tag=1');
});

test('changing another filter preserves an existing bookmark tag_mode, even if an unknown tag was dropped', () => {
  const bookmarked = read('tag=1&tag=2');
  const tokens = [
    ...tokensOf(bookmarked, config),
    { field: SEARCH_FIELD_KEY, operator: 'contains', value: { type: 'string' as const, value: 'saw' } },
  ];
  expect(listAddress(withTokens(bookmarked, tokens))).toBe('/?q=saw&tag=1&tag=2');

  const withDeletedTag = read('tag=1&tag=2&tag=9');
  const edited = [
    ...tokensOf(withDeletedTag, config),
    { field: SEARCH_FIELD_KEY, operator: 'contains', value: { type: 'string' as const, value: 'saw' } },
  ];
  expect(listAddress(withTokens(withDeletedTag, edited))).toBe('/?q=saw&tag=1&tag=2');
});

test('multiple search tokens combine into one space-separated query', () => {
  const combined = withTokens({}, [
    { field: SEARCH_FIELD_KEY, operator: 'contains', value: { type: 'string', value: 'cordless' } },
    { field: SEARCH_FIELD_KEY, operator: 'contains', value: { type: 'string', value: 'drill' } },
  ]);
  expect(combined.q).toBe('cordless drill');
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

test('clearing the bar keeps the location and starts at the first page', () => {
  const filter = read('q=drill&location=3&nested=true&tag=1&offset=50');

  expect(listAddress(withTokens(filter, []))).toBe('/?location=3&nested=true');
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

test('createFieldValueSearchSource ranks exact, prefix, word boundary, and substring ahead of server frequency and survives errors', async () => {
  expect(await brandSource.bootstrap()).toEqual([
    { id: 'ApexTools', label: 'ApexTools' },
    { id: 'BrewLab', label: 'BrewLab' },
    { id: 'Mini Apex', label: 'Mini Apex' },
  ]);

  // Server order intentionally disagrees with match tiers (highest count is substring-only)
  const ranked = createFieldValueSearchSource(async () => [
    { value: 'Snap', count: 9 },
    { value: 'Mini Apex', count: 7 },
    { value: 'ApexTools', count: 2 },
    { value: 'AP', count: 1 },
  ]);
  expect(await ranked.search('ap')).toEqual([
    { id: 'AP', label: 'AP' },
    { id: 'ApexTools', label: 'ApexTools' },
    { id: 'Mini Apex', label: 'Mini Apex' },
    { id: 'Snap', label: 'Snap' },
  ]);

  const broken = createFieldValueSearchSource(async () => {
    throw new Error('offline');
  });
  expect(await broken.bootstrap()).toEqual([]);
  expect(await broken.search('ap')).toEqual([]);
});

test('withLoadedTokens keeps URL filters whose backing query has not loaded yet', () => {
  const existing = {
    tag: [1, 2],
    tag_mode: 'any' as const,
    field: ['brand=ApexTools'],
  };
  const searchOnly = [
    { field: SEARCH_FIELD_KEY, operator: 'contains', value: { type: 'string' as const, value: 'drill' } },
  ];

  // Neither loaded: editing search keeps both tags (and tag_mode) and fields.
  expect(withLoadedTokens(existing, searchOnly, { tags: false, fields: false })).toEqual({
    q: 'drill',
    tag: [1, 2],
    tag_mode: 'any',
    field: ['brand=ApexTools'],
    archived: undefined,
    offset: undefined,
  });

  // Only tags loaded: removing tag tokens clears tags, while unloaded fields stay.
  expect(withLoadedTokens(existing, searchOnly, { tags: true, fields: false })).toEqual({
    q: 'drill',
    tag: undefined,
    tag_mode: undefined,
    field: ['brand=ApexTools'],
    archived: undefined,
    offset: undefined,
  });

  // Only fields loaded: removing field tokens clears fields, while unloaded tags stay.
  expect(withLoadedTokens(existing, searchOnly, { tags: false, fields: true })).toEqual({
    q: 'drill',
    tag: [1, 2],
    tag_mode: 'any',
    field: undefined,
    archived: undefined,
    offset: undefined,
  });

  // Both loaded: clearing tokens clears both tags and fields.
  expect(withLoadedTokens(existing, searchOnly, { tags: true, fields: true })).toEqual({
    q: 'drill',
    tag: undefined,
    tag_mode: undefined,
    field: undefined,
    archived: undefined,
    offset: undefined,
  });
});
