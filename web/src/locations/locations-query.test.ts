import { expect, test } from 'vitest';
import {
  containsLocation,
  holdsLocation,
  locationOptions,
  locationPath,
  withoutLocation,
} from './locations-query';

const shelf = { id: 3, name: 'Shelf', children: [] };
const garage = { id: 2, name: 'Garage', children: [shelf] };
const house = { id: 1, name: 'House', children: [garage] };
const boat = { id: 5, name: 'Boat', children: [] };

test('offers each location with the ones that contain it', () => {
  expect(locationOptions([house, boat])).toEqual([
    { id: 1, name: 'House', containers: '', path: 'House' },
    { id: 2, name: 'Garage', containers: 'House', path: 'House / Garage' },
    { id: 3, name: 'Shelf', containers: 'House / Garage', path: 'House / Garage / Shelf' },
    { id: 5, name: 'Boat', containers: '', path: 'Boat' },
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

test('opens the locations around one to show it, not the location itself', () => {
  expect(containsLocation(house, 3)).toBe(true);
  expect(containsLocation(garage, 3)).toBe(true);
  expect(containsLocation(shelf, 3)).toBe(false);
  expect(containsLocation(boat, 3)).toBe(false);
});

test('leads from the outermost location to the one asked for', () => {
  expect(locationPath([boat, house], 3)).toEqual([house, garage, shelf]);
  expect(locationPath([boat, house], 1)).toEqual([house]);
  expect(locationPath([boat, house], 9)).toEqual([]);
});
