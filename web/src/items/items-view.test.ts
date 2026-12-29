import { describe, expect, test } from 'vitest';
import {
  alignOffsetForPageSize,
  GALLERY_PAGE_SIZE,
  ITEMS_VIEW_STORAGE_KEY,
  isItemsView,
  LIST_PAGE_SIZE,
  pageSizeForView,
  readItemsView,
  writeItemsView,
} from './items-view';

function memoryStorage(initial: Record<string, string> = {}) {
  const entries = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => entries.get(key) ?? null,
    setItem: (key: string, value: string) => {
      entries.set(key, value);
    },
  };
}

describe('items view helpers', () => {
  test('validates view mode strings', () => {
    expect(isItemsView('list')).toBe(true);
    expect(isItemsView('gallery')).toBe(true);
    expect(isItemsView('grid')).toBe(false);
    expect(isItemsView('')).toBe(false);
  });

  test('chooses 50 items per page in list view and 48 in gallery view', () => {
    expect(pageSizeForView('list')).toBe(LIST_PAGE_SIZE);
    expect(pageSizeForView('gallery')).toBe(GALLERY_PAGE_SIZE);
    expect(GALLERY_PAGE_SIZE % 2).toBe(0);
    expect(GALLERY_PAGE_SIZE % 3).toBe(0);
    expect(GALLERY_PAGE_SIZE % 4).toBe(0);
  });

  test('aligns cross-view URL offsets to the active page boundary', () => {
    expect(alignOffsetForPageSize(undefined, 48)).toBeUndefined();
    expect(alignOffsetForPageSize(0, 48)).toBeUndefined();
    expect(alignOffsetForPageSize(48, 50)).toBeUndefined();
    expect(alignOffsetForPageSize(50, 48)).toBe(48);
    expect(alignOffsetForPageSize(96, 50)).toBe(50);
    expect(alignOffsetForPageSize(100, 48)).toBe(96);
  });

  test('reads and writes the view preference in storage', () => {
    const storage = memoryStorage();
    expect(readItemsView(storage)).toBe('list');

    writeItemsView('gallery', storage);
    expect(storage.getItem(ITEMS_VIEW_STORAGE_KEY)).toBe('gallery');
    expect(readItemsView(storage)).toBe('gallery');

    writeItemsView('list', storage);
    expect(readItemsView(storage)).toBe('list');
  });

  test('defaults to list when storage holds an unknown value or throws', () => {
    expect(readItemsView(memoryStorage({ [ITEMS_VIEW_STORAGE_KEY]: 'cards' }))).toBe('list');
    expect(readItemsView(null)).toBe('list');
    expect(
      readItemsView({
        getItem() {
          throw new Error('SecurityError');
        },
      }),
    ).toBe('list');

    expect(() =>
      writeItemsView('gallery', {
        setItem() {
          throw new Error('QuotaExceededError');
        },
      }),
    ).not.toThrow();
    expect(() => writeItemsView('gallery', null)).not.toThrow();
  });
});
