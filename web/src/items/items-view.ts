export type ItemsView = 'list' | 'gallery';

export const ITEMS_VIEW_STORAGE_KEY = 'prince-inventory.items-view';
export const LIST_PAGE_SIZE = 50;
export const GALLERY_PAGE_SIZE = 48;

/** Narrows an arbitrary string (such as a stored preference or control value) to a valid items view. */
export function isItemsView(value: string): value is ItemsView {
  return value === 'list' || value === 'gallery';
}

/** Page size for the active items view (48 in gallery view so 2-, 3-, and 4-column rows end evenly). */
export function pageSizeForView(view: ItemsView): number {
  return view === 'gallery' ? GALLERY_PAGE_SIZE : LIST_PAGE_SIZE;
}

/** Aligns a URL offset to the active view's page boundary so back/shared links stay on full pages. */
export function alignOffsetForPageSize(
  offset: number | undefined,
  pageSize: number,
): number | undefined {
  if (offset === undefined || offset <= 0) {
    return undefined;
  }
  const aligned = Math.floor(offset / pageSize) * pageSize;
  return aligned > 0 ? aligned : undefined;
}

/** Reads the persisted items view from storage, defaulting to `'list'` if unavailable or invalid. */
export function readItemsView(storage?: Pick<Storage, 'getItem'> | null): ItemsView {
  try {
    const resolved = storage === undefined ? defaultStorage() : storage;
    const raw = resolved?.getItem(ITEMS_VIEW_STORAGE_KEY);
    return raw !== null && raw !== undefined && isItemsView(raw) ? raw : 'list';
  } catch {
    return 'list';
  }
}

/** Persists the items view to storage, ignoring errors when storage is unavailable or blocked. */
export function writeItemsView(view: ItemsView, storage?: Pick<Storage, 'setItem'> | null): void {
  try {
    const resolved = storage === undefined ? defaultStorage() : storage;
    resolved?.setItem(ITEMS_VIEW_STORAGE_KEY, view);
  } catch {
    // Ignore storage errors (private browsing, disabled storage, or quota exceeded).
  }
}

function defaultStorage(): Storage | null {
  return typeof window === 'undefined' ? null : window.localStorage;
}
