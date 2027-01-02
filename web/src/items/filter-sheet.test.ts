import { expect, test } from 'vitest';
import { filtersInUse, showItemsLabel, withoutFilters } from './filter-sheet';

test('filtersInUse counts nothing for a search in a location with archived hidden', () => {
  expect(filtersInUse({ q: 'drill', location: 2, nested: true, archived: 'exclude' })).toBe(0);
});

test('filtersInUse counts all tags as one and each field with values or a range as one', () => {
  const filter = {
    tag: [1, 2],
    field: ['brand=ApexTools', 'brand=BrewLab', 'price=5'],
    field_min: ['price=1', 'warranty=2'],
    field_max: ['warranty=9'],
  };

  expect(filtersInUse(filter)).toBe(4);
});

test('filtersInUse counts a choice to include or show only archived items', () => {
  expect(filtersInUse({ archived: 'include' })).toBe(1);
  expect(filtersInUse({ archived: 'only' })).toBe(1);
});

test('withoutFilters removes tags, fields, ranges and archived and keeps search and location', () => {
  const filter = {
    q: 'drill',
    location: 2,
    nested: true,
    tag: [1],
    tag_mode: 'any' as const,
    field: ['brand=ApexTools'],
    field_min: ['price=1'],
    field_max: ['price=9'],
    archived: 'only' as const,
    name: 'saw',
    quantity_min: 1,
    quantity_max: 2,
    created_from: '2027-01-01',
    created_to: '2027-01-02',
    updated_from: '2027-01-03',
    updated_to: '2027-01-04',
    offset: 50,
  };

  const cleared = withoutFilters(filter);

  expect(cleared).toStrictEqual({
    q: 'drill',
    location: 2,
    nested: true,
    tag: undefined,
    tag_mode: undefined,
    field: undefined,
    field_min: undefined,
    field_max: undefined,
    archived: undefined,
    name: undefined,
    quantity_min: undefined,
    quantity_max: undefined,
    created_from: undefined,
    created_to: undefined,
    updated_from: undefined,
    updated_to: undefined,
    offset: undefined,
  });
  expect(filtersInUse(cleared)).toBe(0);
});

test('showItemsLabel names the total, and none while it is unknown', () => {
  expect(showItemsLabel(undefined)).toBe('Show items');
  expect(showItemsLabel(0)).toBe('Show 0 items');
  expect(showItemsLabel(1)).toBe('Show 1 item');
  expect(showItemsLabel(36)).toBe('Show 36 items');
});

test('each item property counts once, and the location never', () => {
  const filter = { name: 'a', quantity_max: 0, created_from: '2027-01-01', location: 3 };

  expect(filtersInUse(filter)).toBe(3);
  expect(filtersInUse({ quantity_min: 1, quantity_max: 2, updated_to: '2027-01-01' })).toBe(2);
});
