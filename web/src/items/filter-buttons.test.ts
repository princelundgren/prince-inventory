import { expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import { filtersWithoutButton, pinnedFilters, togglePin } from './filter-buttons';

const fields = ['brand', 'colour', 'price'].map((key) => ({ key }) as FieldDefinition);

test('without a choice the buttons are Tag and the first two fields', () => {
  expect(pinnedFilters(null, fields)).toEqual(['tag', 'field:brand', 'field:colour']);
});

test('an empty choice means no buttons', () => {
  expect(pinnedFilters([], fields)).toEqual([]);
});

test('a field that is gone has no button and is not stored again', () => {
  const stored = ['field:gone', 'archived', 'field:price'];
  expect(pinnedFilters(stored, fields)).toEqual(['archived', 'field:price']);
  expect(togglePin(stored, fields, 'tag')).toEqual(['archived', 'field:price', 'tag']);
});

test('the first pin stores the default with the new button last', () => {
  expect(togglePin(null, fields, 'field:price')).toEqual([
    'tag',
    'field:brand',
    'field:colour',
    'field:price',
  ]);
});

test('unpinning keeps the order, and pinning again moves the button last', () => {
  const without = togglePin(null, fields, 'field:brand');
  expect(without).toEqual(['tag', 'field:colour']);
  expect(togglePin(without, fields, 'field:brand')).toEqual(['tag', 'field:colour', 'field:brand']);
});

test('only filters in use without a button are counted', () => {
  const filter = {
    tag: [1, 2],
    field: ['brand=Acme', 'colour=red'],
    field_min: ['price=1'],
    field_max: ['price=5'],
    archived: 'only' as const,
  };
  expect(filtersWithoutButton(filter, [])).toBe(5);
  expect(filtersWithoutButton(filter, ['tag', 'field:brand', 'field:price'])).toBe(2);
  expect(filtersWithoutButton({}, ['tag'])).toBe(0);
});

test('item properties in use without a button are counted, and pinned ones are not', () => {
  const filter = { name: 'a', quantity_max: 0, created_to: '2027-01-01', location: 3 };

  expect(filtersWithoutButton(filter, [])).toBe(3);
  expect(filtersWithoutButton(filter, ['name', 'quantity', 'created', 'location'])).toBe(0);
  expect(pinnedFilters(['location', 'updated', 'gone'], fields)).toEqual(['location', 'updated']);
});
