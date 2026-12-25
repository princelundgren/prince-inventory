import { expect, test } from 'vitest';
import type { FieldDefinition, Item } from '../api/generated/model';
import { EMPTY_ITEM, hasChanges, itemChanges, itemForm } from './item-form';

const voltage: FieldDefinition = {
  entity_type: 'item',
  key: 'voltage',
  name: 'Voltage',
  field_type: 'integer',
  unit: 'V',
  default_value: null,
  choices: [],
  multi_choice: false,
  sort_order: 0,
};

const drill: Item = {
  id: 1,
  name: 'Drill',
  description: 'Blue',
  quantity: 2,
  location_id: 3,
  archived: false,
  extra: { voltage: 18 },
  created_at: '2026-12-25T00:00:00.000Z',
  updated_at: '2026-12-25T00:00:00.000Z',
};
const opened = itemForm(drill, [voltage]);

test('sends nothing when nothing was changed', () => {
  const changes = itemChanges(opened, { ...opened }, [voltage]);

  expect(changes.patch).toEqual({});
  expect(hasChanges(changes)).toBe(false);
});

test('sends only what was changed', () => {
  const renamed = itemChanges(opened, { ...opened, name: 'Saw' }, [voltage]);

  expect(renamed.patch).toEqual({ name: 'Saw' });
  expect(hasChanges(renamed)).toBe(true);
  expect(itemChanges(opened, { ...opened, description: '' }, [voltage]).patch).toEqual({
    description: '',
  });
  expect(itemChanges(opened, { ...opened, quantity: '0' }, [voltage]).patch).toEqual({
    quantity: 0,
  });
  expect(itemChanges(opened, { ...opened, fields: { voltage: '12' } }, [voltage]).patch).toEqual({
    extra: { voltage: 12 },
  });
});

test('takes an item out of its location', () => {
  expect(itemChanges(opened, { ...opened, location: '' }, [voltage]).patch).toEqual({
    location_id: null,
  });
});

test('sends all that is filled in for a new item', () => {
  const filled = { ...EMPTY_ITEM, name: 'Saw', quantity: '1', location: '3', fields: { voltage: '' } };

  expect(itemChanges(EMPTY_ITEM, filled, [voltage]).patch).toEqual({
    name: 'Saw',
    quantity: 1,
    location_id: 3,
  });
});

test.each([
  ['', 'Type a whole number.'],
  ['two', 'Type a whole number.'],
])('says what is wrong with the quantity %o', (quantity, problem) => {
  const changes = itemChanges(opened, { ...opened, quantity }, [voltage]);

  expect(changes.quantityProblem).toBe(problem);
  expect(hasChanges(changes)).toBe(true);
});

test('refuses a new item whose quantity was emptied', () => {
  const emptied = { ...EMPTY_ITEM, name: 'Saw' };

  expect(itemChanges(EMPTY_ITEM, emptied, []).quantityProblem).toBe('Type a whole number.');
});

test('counts a custom field that cannot be read as a change', () => {
  const changes = itemChanges(opened, { ...opened, fields: { voltage: 'x' } }, [voltage]);

  expect(changes.fieldProblems).toEqual(new Map([['voltage', 'Type a whole number.']]));
  expect(hasChanges(changes)).toBe(true);
});
