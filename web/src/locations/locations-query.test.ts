import { expect, test } from 'vitest';
import { holdsLocation, locationNames } from './locations-query';

const shelf = { id: 3, name: 'Shelf', children: [] };
const garage = { id: 2, name: 'Garage', children: [shelf] };
const house = { id: 1, name: 'House', children: [garage] };
const boat = { id: 5, name: 'Boat', children: [] };

test('names the locations at every level', () => {
  expect([...locationNames([house, boat])]).toEqual([
    [1, 'House'],
    [2, 'Garage'],
    [3, 'Shelf'],
    [5, 'Boat'],
  ]);
});

test('finds a location at any depth, and none outside', () => {
  expect(holdsLocation(house, 1)).toBe(true);
  expect(holdsLocation(house, 3)).toBe(true);
  expect(holdsLocation(house, 5)).toBe(false);
  expect(holdsLocation(house, undefined)).toBe(false);
});
