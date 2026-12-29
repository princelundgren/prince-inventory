import { expect, test } from 'vitest';
import type { FieldDefinition, Location } from '../api/generated/model';
import { EMPTY_LOCATION, hasChanges, locationChanges, locationForm } from './location-form';

const shelves: FieldDefinition = {
  entity_type: 'location',
  key: 'shelves',
  name: 'Shelves',
  field_type: 'integer',
  unit: null,
  default_value: null,
  choices: [],
  multi_choice: false,
  sort_order: 0,
};

const garage: Location = {
  id: 2,
  name: 'Garage',
  description: 'Cold',
  parent_id: 1,
  extra: { shelves: 4 },
  primary_image_id: null,
  created_at: '2026-12-25T00:00:00.000Z',
  updated_at: '2026-12-25T00:00:00.000Z',
};
const opened = locationForm(garage, [shelves]);

test('reads a location that is in no other as an empty choice', () => {
  expect(locationForm({ ...garage, parent_id: null }, [shelves]).parent).toBe('');
});

test('sends nothing when nothing was changed', () => {
  const changes = locationChanges(opened, { ...opened }, [shelves]);

  expect(changes.patch).toEqual({});
  expect(hasChanges(changes)).toBe(false);
});

test.each([
  [{ name: 'Shed' }, { name: 'Shed' }],
  [{ description: '' }, { description: '' }],
  [{ parent: '5' }, { parent_id: 5 }],
  [{ parent: '' }, { parent_id: null }],
  [{ fields: { shelves: '6' } }, { extra: { shelves: 6 } }],
])('sends only what was changed: %o', (changed, patch) => {
  const changes = locationChanges(opened, { ...opened, ...changed }, [shelves]);

  expect(changes.patch).toEqual(patch);
  expect(hasChanges(changes)).toBe(true);
});

test('leaves out what a new location was not given', () => {
  const filled = { ...EMPTY_LOCATION, name: 'Shed', fields: { shelves: '' } };

  expect(locationChanges(EMPTY_LOCATION, filled, [shelves]).patch).toEqual({ name: 'Shed' });
});

test('counts a custom field that cannot be read as a change', () => {
  const changes = locationChanges(opened, { ...opened, fields: { shelves: 'x' } }, [shelves]);

  expect(changes.fieldProblems).toEqual(new Map([['shelves', 'Type a whole number.']]));
  expect(hasChanges(changes)).toBe(true);
});
