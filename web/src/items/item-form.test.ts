import { expect, test } from 'vitest';
import type { FieldDefinition, Item, Tag } from '../api/generated/model';
import { tagOption } from '../tags/tag-options';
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

const tools: Tag = { id: 1, name: 'tools' };
const cordless: Tag = { id: 2, name: 'cordless' };

const drill: Item = {
  id: 1,
  code: '0000000001',
  name: 'Drill',
  description: 'Blue',
  quantity: 2,
  location_id: 3,
  archived: false,
  picture: null,
  image_ids: [],
  primary_image_id: null,
  extra: { voltage: 18 },
  created_at: '2026-12-25T00:00:00.000Z',
  updated_at: '2026-12-25T00:00:00.000Z',
};
const opened = itemForm(drill, [voltage], [tools, cordless]);

test('sends nothing when nothing was changed', () => {
  const changes = itemChanges(opened, { ...opened }, [voltage]);

  expect(changes.patch).toEqual({});
  expect(changes.tagsChanged).toBe(false);
  expect(hasChanges(changes)).toBe(false);
});

test('ignores reordering of existing tags', () => {
  const reordered = { ...opened, tags: [tagOption(cordless), tagOption(tools)] };
  const changes = itemChanges(opened, reordered, [voltage]);

  expect(changes.patch).toEqual({});
  expect(changes.tagsChanged).toBe(false);
  expect(hasChanges(changes)).toBe(false);
});

test('sends only what was changed', () => {
  const renamed = itemChanges(opened, { ...opened, name: 'Saw' }, [voltage]);

  expect(renamed.patch).toEqual({ name: 'Saw' });
  expect(renamed.tagsChanged).toBe(false);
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

test('tracks existing, cleared, and newly typed tag changes', () => {
  const removedOne = itemChanges(opened, { ...opened, tags: [tagOption(tools)] }, [voltage]);
  expect(removedOne.tagsChanged).toBe(true);
  expect(removedOne.patch).toEqual({ tag_ids: [1] });
  expect(hasChanges(removedOne)).toBe(true);

  const cleared = itemChanges(opened, { ...opened, tags: [] }, [voltage]);
  expect(cleared.tagsChanged).toBe(true);
  expect(cleared.patch).toEqual({ tag_ids: [] });
  expect(hasChanges(cleared)).toBe(true);

  const withNew = itemChanges(
    opened,
    { ...opened, tags: [...opened.tags, { id: 'workshop', label: 'workshop' }] },
    [voltage],
  );
  expect(withNew.tagsChanged).toBe(true);
  expect(withNew.patch).toEqual({});
  expect(hasChanges(withNew)).toBe(true);
});

test('takes an item out of its location', () => {
  expect(itemChanges(opened, { ...opened, location: '' }, [voltage]).patch).toEqual({
    location_id: null,
  });
});

test('sends all that is filled in for a new item', () => {
  const filled = {
    ...EMPTY_ITEM,
    name: 'Saw',
    quantity: '1',
    location: '3',
    tags: [tagOption(tools)],
    fields: { voltage: '' },
  };

  const changes = itemChanges(EMPTY_ITEM, filled, [voltage]);
  expect(changes.tagsChanged).toBe(true);
  expect(changes.patch).toEqual({
    name: 'Saw',
    quantity: 1,
    location_id: 3,
    tag_ids: [1],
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

test('sends a chosen picture, null to clear it, and nothing for a new item without one', () => {
  const withSaw = { ...opened, picture: 'saw' };

  expect(itemChanges(opened, withSaw, [voltage]).patch).toEqual({ picture: 'saw' });
  expect(itemChanges(withSaw, { ...withSaw, picture: '' }, [voltage]).patch).toEqual({
    picture: null,
  });
  expect(itemChanges(EMPTY_ITEM, { ...EMPTY_ITEM, name: 'Saw' }, [voltage]).patch).toEqual({
    name: 'Saw',
  });
  expect(itemForm({ ...drill, picture: 'saw' }, [voltage]).picture).toBe('saw');
});
