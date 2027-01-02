import { afterAll, beforeAll, describe, expect, test, vi } from 'vitest';
import { apiFilter, dayStart, localDay } from './days';

describe('in Europe/Stockholm', () => {
  beforeAll(() => {
    vi.stubEnv('TZ', 'Europe/Stockholm');
  });

  afterAll(() => {
    vi.unstubAllEnvs();
  });

  test('a day starts at local midnight', () => {
    expect(dayStart('2027-01-02')).toBe('2027-01-01T23:00:00.000Z');
    expect(dayStart('2027-07-02')).toBe('2027-07-01T22:00:00.000Z');
  });

  test('the next day starts at its midnight also after a day of 23 hours', () => {
    expect(dayStart('2027-03-28', 1)).toBe('2027-03-28T22:00:00.000Z');
  });

  test('an instant belongs to the local day it falls on', () => {
    expect(localDay('2027-01-01T23:00:00.000Z')).toBe('2027-01-02');
    expect(localDay('2027-01-01T22:59:59.999Z')).toBe('2027-01-01');
  });

  test('there is no start of a day that does not exist', () => {
    expect(dayStart('2027-02-30')).toBeUndefined();
    expect(dayStart('2027-2-3')).toBeUndefined();
    expect(dayStart('now')).toBeUndefined();
  });

  test('the API is asked for whole local days', () => {
    expect(apiFilter({ created_to: '2027-01-02' })).toEqual({
      created_before: '2027-01-02T23:00:00.000Z',
    });
    expect(apiFilter({ updated_from: '2027-01-02', updated_to: '2027-01-02', tag: [1] })).toEqual({
      tag: [1],
      updated_from: '2027-01-01T23:00:00.000Z',
      updated_before: '2027-01-02T23:00:00.000Z',
    });
  });
});

describe('where clocks spring forward at midnight', () => {
  beforeAll(() => {
    vi.stubEnv('TZ', 'America/Havana');
  });

  afterAll(() => {
    vi.unstubAllEnvs();
  });

  test('the day after the short one starts at its own midnight', () => {
    expect(dayStart('2027-03-14', 1)).toBe('2027-03-15T04:00:00.000Z');
  });
});

test('there is no start of a day outside the four-digit years', () => {
  vi.stubEnv('TZ', 'Europe/Stockholm');
  expect(dayStart('0000-01-01')).toBeUndefined();
  vi.stubEnv('TZ', 'UTC');
  expect(dayStart('9999-12-31', 1)).toBeUndefined();
  vi.unstubAllEnvs();
});
