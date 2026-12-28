import { expect, test } from 'vitest';
import {
  fieldFilterValues,
  FilterError,
  inLocation,
  listAddress,
  readFilter,
  tryReadFilter,
  withFieldValues,
  withTags,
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
