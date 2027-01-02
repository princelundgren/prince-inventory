import { describe, expect, test } from 'vitest';
import type { FieldDefinition, Tag } from '../api/generated/model';
import {
  fieldFilterValues,
  FilterError,
  inLocation,
  listAddress,
  readFilter,
  tryReadFilter,
  withFieldValues,
  withoutUnknown,
  withTags,
  type ItemFilter,
} from './item-filter';

function read(query: string) {
  return readFilter(new URLSearchParams(query));
}

test('an address and its filter say the same', () => {
  const address =
    '/?q=red+drill&location=3&nested=true&tag=1&tag=2&tag_mode=any&field=voltage%3D12&field=note%3Da%26b&archived=only&offset=50';

  const filter = read(address.slice(2));

  expect(filter).toEqual({
    q: 'red drill',
    location: 3,
    nested: true,
    tag: [1, 2],
    tag_mode: 'any',
    field: ['voltage=12', 'note=a&b'],
    archived: 'only',
    offset: 50,
  });
  expect(listAddress(filter)).toBe(address);
});

test('withTags switches to tag_mode=any when adding tags, preserves AND on removal, and clears for one or none', () => {
  expect(listAddress(withTags({ q: 'drill', offset: 50 }, [1]))).toBe('/?q=drill&tag=1');
  expect(listAddress(withTags({ q: 'drill', offset: 50 }, [1, 2, 1]))).toBe(
    '/?q=drill&tag=1&tag=2&tag_mode=any',
  );
  // Removing one tag from a 3-tag bookmarked AND filter keeps AND mode
  expect(listAddress(withTags({ tag: [1, 2, 3] }, [1, 2]))).toBe('/?tag=1&tag=2');
  // Adding a new tag switches to OR mode
  expect(listAddress(withTags({ tag: [1, 2] }, [1, 2, 3]))).toBe('/?tag=1&tag=2&tag=3&tag_mode=any');
  expect(listAddress(withTags({ tag: [1, 2], tag_mode: 'any' }, []))).toBe('/');
});

test('fieldFilterValues and withFieldValues replace one key without touching others', () => {
  const filter = read('field=brand%3DApexTools&field=condition%3DGood&field=brand%3DBrewLab');
  expect(fieldFilterValues(filter, 'brand')).toEqual(['ApexTools', 'BrewLab']);

  const updated = withFieldValues(filter, 'brand', ['VoltCore', 'ApexTools']);
  expect(listAddress(updated)).toBe(
    '/?field=condition%3DGood&field=brand%3DVoltCore&field=brand%3DApexTools',
  );

  const cleared = withFieldValues(updated, 'brand', []);
  expect(listAddress(cleared)).toBe('/?field=condition%3DGood');
});

test.each(['', 'q=', 'q=+', 'offset=0'])('an address with "%s" is the whole list', (query) => {
  expect(read(query)).toEqual({});
  expect(listAddress(read(query))).toBe('/');
});

test('leaves out an empty search and the first page', () => {
  expect(listAddress({ q: '  ', offset: 0, tag: [1] })).toBe('/?tag=1');
});

test('gives the error of a refused address back', () => {
  expect(tryReadFilter(new URLSearchParams('q=drill'))).toEqual({ q: 'drill' });
  expect(tryReadFilter(new URLSearchParams('archived=all'))).toBeInstanceOf(FilterError);
});

test('a location is chosen together with the ones inside it', () => {
  expect(listAddress(inLocation(read('q=drill'), 7))).toBe('/?q=drill&location=7&nested=true');
});

test('another location keeps the other filters and starts at the first page', () => {
  const filter = read('q=drill&location=3&nested=true&tag=1&offset=50');

  expect(listAddress(inLocation(filter, 7))).toBe('/?q=drill&location=7&nested=true&tag=1');
  expect(listAddress(inLocation(filter, undefined))).toBe('/?q=drill&tag=1');
});

test.each([
  'location=garage',
  'location=',
  'location=-1',
  'tag=1&tag=x',
  'offset=1.5',
  'offset=9007199254740993',
  'nested=yes',
  'nested=toString',
  'archived=all',
  'tag_mode=some',
  'tag_mode=',
  'tag_mode=all&tag_mode=any',
  'location=1&location=2',
])('refuses %s', (query) => {
  expect(() => read(query)).toThrow(FilterError);
});

describe('withoutUnknown', () => {
  const tags = [{ id: 1, name: 'a' }] as Tag[];

  test('drops tags and fields that no longer exist', () => {
    const filter: ItemFilter = {
      tag: [1, 9],
      tag_mode: 'any',
      field: ['gone=x'],
      field_min: ['gone=1'],
      field_max: ['gone=2'],
    };

    expect(withoutUnknown(filter, tags, [])).toEqual({
      tag: [1],
      tag_mode: undefined,
      field: undefined,
      field_min: undefined,
      field_max: undefined,
    });
  });

  test('drops a value that a choice or yes-or-no field cannot hold', () => {
    const fields = [
      { key: 'radio', field_type: 'choice', choices: ['LoRa'] },
      { key: 'spare', field_type: 'boolean', choices: [] },
      { key: 'note', field_type: 'text', choices: [] },
    ] as unknown as FieldDefinition[];
    const filter = {
      field: ['radio=LoRa', 'radio=Zigbee', 'spare=true', 'spare=maybe', 'note=any'],
    };

    expect(withoutUnknown(filter, undefined, fields).field).toEqual([
      'radio=LoRa',
      'spare=true',
      'note=any',
    ]);
  });

  test('keeps what it cannot check yet', () => {
    const filter = { tag: [9], field: ['gone=x'] };

    expect(withoutUnknown(filter, undefined, undefined)).toMatchObject(filter);
  });
});

test('the address holds the item property filters', () => {
  const address =
    '/?name=drill&quantity_min=1&quantity_max=0&created_from=2027-01-01&created_to=2027-01-02&updated_from=2027-01-03&updated_to=2027-01-04';

  expect(listAddress(read(address.slice(2)))).toBe(address);
});

test('an item property the address cannot have is refused', () => {
  for (const query of ['quantity_min=x', 'quantity_max=-1', 'created_from=now', 'updated_to=2027-02-30']) {
    expect(() => read(query), query).toThrow(FilterError);
  }
});
