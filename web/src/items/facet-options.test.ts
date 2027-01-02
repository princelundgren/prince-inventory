import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import {
  archivedButtonSummary,
  dedupeFieldValues,
  disjunctiveFilterParams,
  facetButtonSummary,
  limitFacetRows,
  mergeFieldFacetOptions,
  mergeTagFacetOptions,
  organizeFacetOptions,
  toggleSelection,
  type FacetOption,
} from './facet-options';

function field(key: string, rest: Partial<FieldDefinition> = {}): FieldDefinition {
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

test('disjunctiveFilterParams keeps other constraints while excluding the current facet', () => {
  const filter = {
    q: ' drill ',
    location: 2,
    nested: true,
    archived: 'include' as const,
    tag: [1, 2],
    tag_mode: 'any' as const,
    field: ['brand=ApexTools', 'brand=BrewLab', 'condition=Good'],
    offset: 50,
  };

  expect(disjunctiveFilterParams(filter, { kind: 'field', key: 'brand' })).toEqual({
    q: 'drill',
    location: 2,
    nested: true,
    archived: 'include',
    tag: [1, 2],
    tag_mode: 'any',
    field: ['condition=Good'],
  });

  expect(disjunctiveFilterParams(filter, { kind: 'tag' })).toEqual({
    q: 'drill',
    location: 2,
    nested: true,
    archived: 'include',
    field: ['brand=ApexTools', 'brand=BrewLab', 'condition=Good'],
  });
});

test('organizeFacetOptions shows Top 5 + full A-Z when empty search and more than 5 options', () => {
  const options: FacetOption[] = [
    { value: 'zeta', label: 'Zeta', count: 10 },
    { value: 'alpha', label: 'Alpha', count: 1 },
    { value: 'delta', label: 'Delta', count: 7 },
    { value: 'beta', label: 'Beta', count: 7 },
    { value: 'gamma', label: 'Gamma', count: 4 },
    { value: 'epsilon', label: 'Epsilon', count: 2 },
  ];

  const organized = organizeFacetOptions(options, '');

  expect(organized.top.map((o) => o.label)).toEqual(['Zeta', 'Beta', 'Delta', 'Gamma', 'Epsilon']);
  expect(organized.all.map((o) => o.label)).toEqual([
    'Alpha',
    'Beta',
    'Delta',
    'Epsilon',
    'Gamma',
    'Zeta',
  ]);
});

test('organizeFacetOptions avoids duplication when 5 or fewer options exist or when searching', () => {
  const five: FacetOption[] = [
    { value: 'b', label: 'BrewLab', count: 2 },
    { value: 'a', label: 'ApexTools', count: 5 },
    { value: 'c', label: 'CoreTech', count: 2 },
    { value: 'g', label: 'GripCo', count: 1 },
    { value: 'h', label: 'HexWorks', count: 1 },
  ];

  const small = organizeFacetOptions(five, '');
  expect(small.top).toEqual([]);
  expect(small.all.map((o) => o.label)).toEqual([
    'ApexTools',
    'BrewLab',
    'CoreTech',
    'GripCo',
    'HexWorks',
  ]);

  const searched = organizeFacetOptions(
    [
      ...five,
      { value: 'd', label: 'Delta', count: 9 },
      { value: 'e', label: 'Echo', count: 8 },
      { value: 'f', label: 'Apex Mini', count: 1 },
    ],
    'apex',
  );
  expect(searched.top).toEqual([]);
  expect(searched.all.map((o) => o.label)).toEqual(['ApexTools', 'Apex Mini']);
});

test('mergeTagFacetOptions and mergeFieldFacetOptions retain zero-count selected options', () => {
  const tags = mergeTagFacetOptions(
    [{ id: 1, name: 'tools', count: 4 }],
    [
      { id: 1, name: 'tools' },
      { id: 2, name: 'kitchen' },
    ],
    [1, 2],
  );
  expect(tags).toEqual([
    { value: '1', label: 'tools', count: 4 },
    { value: '2', label: 'kitchen', count: 0 },
  ]);

  const boolField = field('opened', { field_type: 'boolean' });
  const boolOptions = mergeFieldFacetOptions(boolField, [{ value: 'true', count: 3 }], ['false']);
  expect(boolOptions).toEqual([
    { value: 'true', label: 'Yes', count: 3 },
    { value: 'false', label: 'No', count: 0 },
  ]);
});

test('facetButtonSummary, archivedButtonSummary, and toggleSelection format active states cleanly', () => {
  expect(facetButtonSummary('Brand', [])).toEqual({ label: 'Brand', isActive: false });
  expect(facetButtonSummary('Brand', ['ApexTools'])).toEqual({
    label: 'Brand: ApexTools',
    isActive: true,
  });
  expect(facetButtonSummary('Brand', ['ApexTools', 'BrewLab'])).toEqual({
    label: 'Brand',
    badgeCount: 2,
    isActive: true,
  });
  expect(facetButtonSummary('Brand', ['A very long manufacturer brand name']).label).toMatch(/…$/);

  expect(archivedButtonSummary(undefined)).toEqual({ label: 'Archived', isActive: false });
  expect(archivedButtonSummary('include')).toEqual({
    label: 'Archived: Included',
    isActive: true,
  });
  expect(archivedButtonSummary('only')).toEqual({ label: 'Archived: Only', isActive: true });

  expect(toggleSelection(['a', 'b'], 'c')).toEqual(['a', 'b', 'c']);
  expect(toggleSelection(['a', 'b'], 'a')).toEqual(['b']);
});

test('limitFacetRows caps unselected rows while keeping selected options visible', () => {
  const options: FacetOption[] = [
    { value: 'a', label: 'A', count: 1 },
    { value: 'b', label: 'B', count: 1 },
    { value: 'c', label: 'C', count: 1 },
    { value: 'd', label: 'D', count: 1 },
    { value: 'z', label: 'Z', count: 1 },
  ];

  expect(limitFacetRows(options, new Set(), 5)).toEqual({ visible: options, hiddenCount: 0 });
  expect(limitFacetRows(options, new Set(['z']), 3)).toEqual({
    visible: [options[0]!, options[1]!, options[4]!],
    hiddenCount: 2,
  });
});

test('organizeFacetOptions sorts numeric fields including decimals and negatives by value', () => {
  const voltage = field('voltage', { field_type: 'float', unit: 'V' });
  const options = mergeFieldFacetOptions(
    voltage,
    [
      { value: '100', count: 1 },
      { value: '12', count: 6 },
      { value: '5', count: 3 },
      { value: '24', count: 2 },
      { value: '3.3', count: 4 },
      { value: '48', count: 5 },
      { value: '1.5', count: 2 },
      { value: '1.25', count: 2 },
      { value: '-5', count: 1 },
      { value: '-10', count: 1 },
    ],
    [],
  );

  expect(organizeFacetOptions(options, '').all.map((o) => o.label)).toEqual([
    '-10 V',
    '-5 V',
    '1.25 V',
    '1.5 V',
    '3.3 V',
    '5 V',
    '12 V',
    '24 V',
    '48 V',
    '100 V',
  ]);
});

test('mergeFieldFacetOptions combines equal numeric spellings and keeps the selected spelling', () => {
  const weight = field('weight', { field_type: 'float', unit: 'kg' });
  const merged = mergeFieldFacetOptions(
    weight,
    [
      { value: '2', count: 1 },
      { value: '2.0', count: 1 },
      { value: '3.5', count: 4 },
    ],
    ['2.0'],
  );

  expect(merged).toEqual([
    { value: '2.0', label: '2.0 kg', count: 2, number: 2 },
    { value: '3.5', label: '3.5 kg', count: 4, number: 3.5 },
  ]);
});

test('mergeFieldFacetOptions keeps whole numbers beyond 2^53 apart', () => {
  const serial = field('serial', { field_type: 'integer' });
  const merged = mergeFieldFacetOptions(
    serial,
    [
      { value: '9007199254740992', count: 1 },
      { value: '9007199254740993', count: 1 },
    ],
    [],
  );

  expect(merged.map((o) => o.value)).toEqual(['9007199254740992', '9007199254740993']);
});

test('dedupeFieldValues collapses equal numeric spellings so one toggle clears both', () => {
  const weight = field('weight', { field_type: 'float', unit: 'kg' });
  const selected = dedupeFieldValues(weight, ['2', '2.0', '3.5']);
  expect(selected).toEqual(['2.0', '3.5']);
  expect(toggleSelection(selected, '2.0')).toEqual(['3.5']);
});

test('option counts keep the item property filters', () => {
  const filter = { name: 'saw', quantity_max: 0, updated_to: '2027-01-02' };

  expect(disjunctiveFilterParams(filter, { kind: 'tag' })).toMatchObject({
    name: 'saw',
    quantity_max: 0,
    updated_before: expect.stringMatching(/^2027-01-0[23]T/),
  });
});

test('disjunctiveFilterParams leaves out only the bounds of the property it is asked for', () => {
  const filter = {
    tag: [1],
    field: ['brand=ApexTools'],
    quantity_min: 2,
    quantity_max: 5,
    created_from: '2027-01-01',
    created_to: '2027-01-02',
    name: 'saw',
  };
  expect(disjunctiveFilterParams(filter, { kind: 'property', property: 'quantity' })).toEqual({
    tag: [1],
    field: ['brand=ApexTools'],
    name: 'saw',
    created_from: expect.any(String),
    created_before: expect.any(String),
  });
  expect(disjunctiveFilterParams(filter, { kind: 'property', property: 'created' })).toEqual({
    tag: [1],
    field: ['brand=ApexTools'],
    name: 'saw',
    quantity_min: 2,
    quantity_max: 5,
  });
});
