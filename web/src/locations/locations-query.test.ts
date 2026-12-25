import { expect, test } from 'vitest';
import {
  holdsLocation,
  locationNames,
  locationOptions,
  locationPath,
  withoutLocation,
} from './locations-query';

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

test('offers each location with the ones that contain it', () => {
  expect(locationOptions([house, boat])).toEqual([
    { id: 1, path: 'House' },
    { id: 2, path: 'House / Garage' },
    { id: 3, path: 'House / Garage / Shelf' },
    { id: 5, path: 'Boat' },
  ]);
});

test('leaves out a location with those inside it', () => {
  expect(withoutLocation([house, boat], 2)).toEqual([{ ...house, children: [] }, boat]);
  expect(withoutLocation([house, boat], undefined)).toEqual([house, boat]);
});

test('finds a location at any depth, and none outside', () => {
  expect(holdsLocation(house, 1)).toBe(true);
  expect(holdsLocation(house, 3)).toBe(true);
  expect(holdsLocation(house, 5)).toBe(false);
  expect(holdsLocation(house, undefined)).toBe(false);
});

test('leads from the outermost location to the one asked for', () => {
  expect(locationPath([boat, house], 3)).toEqual([house, garage, shelf]);
  expect(locationPath([boat, house], 1)).toEqual([house]);
  expect(locationPath([boat, house], 9)).toEqual([]);
});
