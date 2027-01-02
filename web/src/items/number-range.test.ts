import { describe, expect, test } from 'vitest';
import type { FieldDefinition } from '../api/generated/model';
import { disjunctiveFilterParams } from './facet-options';
import { listAddress, readFilter } from './item-filter';
import {
  boundsFromThumbs,
  dayNumber,
  fieldBounds,
  numberFieldSummary,
  parseNumber,
  sliderScale,
  thumbPositions,
  withDecimalPoint,
  withFieldBounds,
  withKnownBounds,
} from './number-range';

const field = (
  key: string,
  field_type: FieldDefinition['field_type'],
  unit: string | null = null,
): FieldDefinition => ({
    entity_type: 'item',
    key,
    name: 'Price',
    field_type,
    unit,
    choices: [],
    multi_choice: false,
    default_value: null,
    sort_order: 0,
  });

const read = (query: string) => readFilter(new URLSearchParams(query));

describe('bounds in the address', () => {
  test('are read and written as typed', () => {
    const query = 'field_min=price%3D1.50&field_max=price%3D500';

    expect(fieldBounds(read(query), 'price')).toEqual({ min: '1.50', max: '500' });
    expect(listAddress(read(query))).toBe(`/?${query}`);
  });

  test('take the strictest of repeated ones', () => {
    const filter = read(
      'field_min=price%3D5&field_min=price%3D40&field_max=price%3D100&field_max=price%3D90',
    );

    expect(fieldBounds(filter, 'price')).toEqual({ min: '40', max: '90' });
  });

  test('with no number do not count as zero', () => {
    const filter = read('field_min=price%3D-5&field_min=price%3Dabc');

    expect(fieldBounds(filter, 'price')).toEqual({ min: '-5' });
  });

  test('are replaced for one field, from the first page', () => {
    const filter = read('field_min=price%3D5&field_min=volts%3D2&field=price%3D7&offset=50');

    const next = withFieldBounds(filter, 'price', { max: '9' });

    expect(next).toMatchObject({
      field: ['price=7'],
      field_min: ['volts=2'],
      field_max: ['price=9'],
      offset: undefined,
    });
  });

  test('of a gone field, another type or with no number are dropped', () => {
    const filter = read(
      'field_min=price%3D5&field_min=gone%3D1&field_min=note%3D1&field_max=price%3Dabc',
    );

    const next = withKnownBounds(filter, [field('price', 'float'), field('note', 'text')]);

    expect(next.field_min).toEqual(['price=5']);
    expect(next.field_max).toBeUndefined();
  });

  test('of other fields stay in a facet count, those of the facet field do not', () => {
    const filter = read('field_min=price%3D5&field_max=volts%3D9&field=volts%3D3&tag=1');

    expect(disjunctiveFilterParams(filter, { kind: 'field', key: 'volts' })).toEqual({
      tag: [1],
      field_min: ['price=5'],
    });
    expect(disjunctiveFilterParams(filter, { kind: 'tag' })).toEqual({
      field: ['volts=3'],
      field_min: ['price=5'],
      field_max: ['volts=9'],
    });
  });
});

describe('parseNumber', () => {
  test.each([
    ['12', 12],
    ['-1.5', -1.5],
    ['.5', 0.5],
    ['1e3', 1000],
  ])('reads %s', (text, number) => {
    expect(parseNumber(text)).toBe(number);
  });

  test.each(['', ' 1', '1,5', '0x10', 'Infinity', '1e999', 'abc', '-'])('refuses "%s"', (text) => {
    expect(parseNumber(text)).toBeUndefined();
  });
});

describe('withDecimalPoint', () => {
  test.each([
    ['1,5', '1.5'],
    ['-12,25', '-12.25'],
    [',5', '.5'],
    ['0,0005', '0.0005'],
    ['1,000', '1,000'],
    ['1,234,5', '1,234,5'],
    ['1.5', '1.5'],
  ])('reads "%s" as "%s"', (typed, read) => {
    expect(withDecimalPoint(typed)).toBe(read);
  });
});

describe('numberFieldSummary', () => {
  const price = field('price', 'float', 'USD');

  test.each([
    [{ min: '100', max: '500' }, 'Price: 100–500 USD'],
    [{ min: '100' }, 'Price: from 100 USD'],
    [{ max: '500' }, 'Price: up to 500 USD'],
    [{}, 'Price'],
  ])('shows %o', (bounds, label) => {
    expect(numberFieldSummary(price, [], bounds).label).toBe(label);
  });

  test('shows an exact value alone and counts it beside a range', () => {
    expect(numberFieldSummary(price, ['12'], {}).label).toBe('Price: 12 USD');
    expect(numberFieldSummary(price, ['12'], { min: '1' })).toEqual({
      label: 'Price',
      badgeCount: 2,
      isActive: true,
    });
  });
});

describe('slider', () => {
  test('needs two distinct values', () => {
    expect(sliderScale([], 'integer')).toBeUndefined();
    expect(sliderScale([3, 3], 'float')).toBeUndefined();
  });

  test('steps through whole numbers for an integer field', () => {
    const scale = sliderScale([36, 0, 12], 'integer')!;

    expect([scale.first, scale.last, scale.valueAt(7)]).toEqual([0, 36, 7]);
  });

  test('gives float values without rounding errors and keeps its ends exact', () => {
    const scale = sliderScale([0.99, 14.95], 'float')!;
    const values = Array.from({ length: scale.last - scale.first + 1 }, (_, index) =>
      scale.valueAt(scale.first + index),
    );

    expect(values[0]).toBe(0.99);
    expect(values.at(-1)).toBe(14.95);
    expect(values.every((value) => String(value).length <= 5)).toBe(true);
    expect(values.length).toBeGreaterThan(100);
  });

  test.each([
    [0.29, 1.29],
    [2.3, 3.5],
  ])('has no second step for an end that binary rounding moves: %s to %s', (low, high) => {
    const scale = sliderScale([low, high], 'float')!;

    expect(scale.valueAt(scale.first + 1)).toBeGreaterThan(low);
    expect(scale.valueAt(scale.last - 1)).toBeLessThan(high);
  });

  test.each([
    [-1e308, 1e308],
    [0, 1e-308],
    [1e15, 1e15 + 1],
  ])('is left out where positions cannot be whole numbers: %s to %s', (low, high) => {
    expect(sliderScale([low, high], 'float')).toBeUndefined();
  });

  test('steps in tens over a span of thousands', () => {
    const scale = sliderScale([0, 2500], 'float')!;

    expect(scale.valueAt(scale.first + 3)).toBe(30);
  });

  const scale = sliderScale([10, 90], 'integer')!;

  test('puts a thumb without a bound, or a bound outside it, at its end', () => {
    expect(thumbPositions(scale, {})).toEqual([10, 90]);
    expect(thumbPositions(scale, { min: '1', max: '500' })).toEqual([10, 90]);
    expect(thumbPositions(scale, { min: '80', max: '20' })).toEqual([80, 80]);
  });

  test('keeps the typed bound of the thumb that did not move', () => {
    expect(boundsFromThumbs(scale, { max: '500' }, [30, 90])).toEqual({ min: '30', max: '500' });
    expect(boundsFromThumbs(scale, { min: '12.5' }, [13, 70])).toEqual({
      min: '12.5',
      max: '70',
    });
  });

  test('takes a thumb moved to its end as no bound', () => {
    expect(boundsFromThumbs(scale, { min: '30', max: '70' }, [10, 90])).toEqual({
      min: undefined,
      max: undefined,
    });
  });
});

describe('ranges of days', () => {
  const days = (...all: string[]) => sliderScale(all.map((day) => dayNumber(day)!), 'date')!;

  test('numbers the calendar days one apart, across a year', () => {
    expect(dayNumber('2027-01-01')! - dayNumber('2026-12-31')!).toBe(1);
    expect(dayNumber('2027-02-30')).toBeUndefined();
    expect(dayNumber('2027')).toBeUndefined();
  });

  test('slides one day at a step and writes the day a thumb stands on', () => {
    const scale = days('2026-12-30', '2027-01-03', '2027-01-01');
    expect(scale.last - scale.first).toBe(4);
    expect(boundsFromThumbs(scale, {}, [scale.first + 2, scale.last - 1])).toEqual({
      min: '2027-01-01',
      max: '2027-01-02',
    });
  });

  test('rests at an end for a typed day outside it, and keeps it', () => {
    const scale = days('2027-01-01', '2027-01-31');
    const bounds = { min: '2025-06-01' };
    expect(thumbPositions(scale, bounds)).toEqual([scale.first, scale.last]);
    expect(boundsFromThumbs(scale, bounds, [scale.first, scale.last - 1])).toEqual({
      min: '2025-06-01',
      max: '2027-01-30',
    });
  });

  test('has no slider over a single day', () => {
    expect(sliderScale([dayNumber('2027-01-01')!, dayNumber('2027-01-01')!], 'date')).toBeUndefined();
  });

  test('keeps the bounds of a date field that are days', () => {
    const filter = { field_min: ['bought=2027-01-01'], field_max: ['bought=2027'] };
    const known = withKnownBounds(filter, [field('bought', 'date')]);
    expect(known).toEqual({ field_min: ['bought=2027-01-01'], field_max: undefined });
    expect(fieldBounds(known, 'bought')).toEqual({ min: '2027-01-01', max: undefined });
  });
});
