import { describe, expect, test, vi } from 'vitest';
import type { FieldValueCount } from '../api/generated/model';
import {
  committedFieldValue,
  fieldValueCountLabel,
  fieldValueSource,
  hasLineBreak,
  insertMultilinePaste,
  lazyFieldValueSource,
  selectedFieldValueOption,
} from './field-value-options';

const STORED: FieldValueCount[] = [
  { value: 'Makita', count: 4 },
  { value: 'Bosch', count: 2 },
  { value: 'Makita Pro', count: 1 },
  { value: 'usb-c', count: 1 },
];

describe('fieldValueSource', () => {
  test('bootstraps stored values in most-used order on focus', async () => {
    const source = fieldValueSource(STORED);
    const items = await source.bootstrap();

    expect(items.map((item) => item.label)).toEqual(['Makita', 'Bosch', 'Makita Pro', 'usb-c']);
    expect(items[0]?.auxiliaryData).toEqual({ value: 'Makita', count: 4 });
  });

  test('filters stored values case-insensitively and appends a Use row for partial input', async () => {
    const source = fieldValueSource(STORED);
    const items = await source.search('  mak  ');

    expect(items.map((item) => item.label)).toEqual(['Makita', 'Makita Pro', 'Use "mak"']);
    expect(items[2]?.auxiliaryData).toEqual({ value: 'mak', isCustom: true });
    expect(committedFieldValue(items[2]!)).toBe('mak');
  });

  test('suppresses the Use row on exact match and offers it when casing differs', async () => {
    const source = fieldValueSource(STORED);

    const exact = await source.search('Makita');
    expect(exact.map((item) => item.label)).toEqual(['Makita', 'Makita Pro']);
    expect(exact.some((item) => item.auxiliaryData?.isCustom)).toBe(false);

    const diffCase = await source.search('USB-C');
    expect(diffCase.map((item) => item.label)).toEqual(['usb-c', 'Use "USB-C"']);
    expect(committedFieldValue(diffCase[1]!)).toBe('USB-C');
  });

  test('offers a single Use row for a brand-new value and ignores blank input', async () => {
    const source = fieldValueSource(STORED);

    const fresh = await source.search('DeWalt');
    expect(fresh).toHaveLength(1);
    expect(fresh[0]?.label).toBe('Use "DeWalt"');
    expect(committedFieldValue(fresh[0]!)).toBe('DeWalt');

    expect(await source.search('   ')).toEqual([]);
  });

  test('keeps the Use row visible within maxMenuItems when many values match', async () => {
    const many: FieldValueCount[] = Array.from({ length: 15 }, (_, index) => ({
      value: `Brand ${index + 1}`,
      count: 15 - index,
    }));
    const source = fieldValueSource(many, 10);

    const items = await source.search('Brand');
    expect(items).toHaveLength(10);
    expect(items[9]?.label).toBe('Use "Brand"');
    expect(items[9]?.auxiliaryData).toEqual({ value: 'Brand', isCustom: true });
  });

  test('promotes an exact match ahead of prefix matches so it is not truncated', async () => {
    const many: FieldValueCount[] = [
      ...Array.from({ length: 12 }, (_, index) => ({
        value: `Bolt M${index + 1}`,
        count: 20 - index,
      })),
      { value: 'Bolt', count: 1 },
    ];
    const source = fieldValueSource(many, 10);

    const items = await source.search('Bolt');
    expect(items[0]?.label).toBe('Bolt');
    expect(items.some((item) => item.auxiliaryData?.isCustom)).toBe(false);
  });
});

describe('field value helpers', () => {
  test('detects line breaks for the TextArea fallback', () => {
    expect(hasLineBreak('')).toBe(false);
    expect(hasLineBreak('Makita 18V')).toBe(false);
    expect(hasLineBreak('Line 1\nLine 2')).toBe(true);
    expect(hasLineBreak('Line 1\r\nLine 2')).toBe(true);
    expect(hasLineBreak('Line 1\rLine 2')).toBe(true);
  });

  test('inserts multi-line paste text at the selection and ignores single-line paste', () => {
    expect(insertMultilinePaste('Makita', 'Pro', 6, 6)).toBeUndefined();
    expect(insertMultilinePaste('', 'Makita\r\n', 0, 0)).toBeUndefined();
    expect(insertMultilinePaste('', '\nMakita\n', 0, 0)).toBeUndefined();
    expect(insertMultilinePaste('', 'Line 1\nLine 2', 0, 0)).toBe('Line 1\nLine 2');
    expect(insertMultilinePaste('Hello world', 'A\nB', 6, 11)).toBe('Hello A\nB');
    expect(insertMultilinePaste('Prefix ', 'Line 1\r\nLine 2', null, null)).toBe(
      'Prefix Line 1\r\nLine 2',
    );
  });

  test('maps selected and committed values cleanly', () => {
    expect(selectedFieldValueOption('')).toBeNull();
    const selected = selectedFieldValueOption('Bosch');
    expect(selected).toEqual({
      id: 'value:Bosch',
      label: 'Bosch',
      auxiliaryData: { value: 'Bosch' },
    });
    expect(committedFieldValue(selected)).toBe('Bosch');
    expect(committedFieldValue(null)).toBe('');
  });

  test('formats singular and plural record counts per entity type', () => {
    expect(fieldValueCountLabel(1, 'item')).toBe('1 item');
    expect(fieldValueCountLabel(3, 'item')).toBe('3 items');
    expect(fieldValueCountLabel(1, 'location')).toBe('1 location');
    expect(fieldValueCountLabel(2, 'location')).toBe('2 locations');
  });
});

describe('lazyFieldValueSource', () => {
  test('defers loading until bootstrap or non-blank search', async () => {
    const load = vi.fn(async () => STORED);
    const source = lazyFieldValueSource(load);

    expect(load).not.toHaveBeenCalled();
    expect(await source.search('   ')).toEqual([]);
    expect(load).not.toHaveBeenCalled();

    const initial = await source.bootstrap();
    expect(load).toHaveBeenCalledTimes(1);
    expect(initial.map((item) => item.label)).toEqual(['Makita', 'Bosch', 'Makita Pro', 'usb-c']);

    const matches = await source.search('mak');
    expect(matches.map((item) => item.label)).toEqual(['Makita', 'Makita Pro', 'Use "mak"']);
  });

  test('falls back to the Use row when loading fails', async () => {
    const source = lazyFieldValueSource(async () => {
      throw new Error('offline');
    });

    expect(await source.bootstrap()).toEqual([]);
    const matches = await source.search('DeWalt');
    expect(matches.map((item) => item.label)).toEqual(['Use "DeWalt"']);
  });
});
