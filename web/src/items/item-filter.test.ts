import { expect, test } from 'vitest';
import { FilterError, inLocation, listAddress, readFilter, tryReadFilter } from './item-filter';

function read(query: string) {
  return readFilter(new URLSearchParams(query));
}

test('an address and its filter say the same', () => {
  const address =
    '/?q=red+drill&location=3&nested=true&tag=1&tag=2&field=voltage%3D12&field=note%3Da%26b&archived=only&offset=50';

  const filter = read(address.slice(2));

  expect(filter).toEqual({
    q: 'red drill',
    location: 3,
    nested: true,
    tag: [1, 2],
    field: ['voltage=12', 'note=a&b'],
    archived: 'only',
    offset: 50,
  });
  expect(listAddress(filter)).toBe(address);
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
  'location=1&location=2',
])('refuses %s', (query) => {
  expect(() => read(query)).toThrow(FilterError);
});
