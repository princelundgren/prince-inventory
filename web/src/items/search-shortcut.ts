import { FilterError, tryReadFilter } from './item-filter';

/** What a navigation carries to ask the item list to focus its search. */
export const FOCUS_SEARCH_STATE = { focusSearch: true };

/**
 * Whether the navigation that led here asks for the search. Going back or reloading does not ask
 * again, though the history entry still carries the state.
 */
export function wantsSearchFocus(state: unknown, navigationType: string): boolean {
  return (
    navigationType !== 'POP' &&
    typeof state === 'object' &&
    state !== null &&
    'focusSearch' in state &&
    state.focusSearch === true
  );
}

/**
 * The address whose search the shortcut goes to: the open item list with its filters, and the
 * unfiltered one from another page or from a list that cannot be shown, which has no search.
 */
export function searchAddress(pathname: string, search: string): string {
  if (pathname !== '/') {
    return '/';
  }
  return tryReadFilter(new URLSearchParams(search)) instanceof FilterError ? '/' : `/${search}`;
}

/** An open dialog, or an open popover that is or holds a dialog, menu or list of choices. */
const OVERLAY_ROLES = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]';
const OPEN_OVERLAY = `dialog[open], :popover-open:is(${OVERLAY_ROLES}, :has(${OVERLAY_ROLES}))`;

/** Whether something is open over the page, which keeps the keys to itself. */
export function isOverlayOpen(root: Pick<Document, 'querySelector'>): boolean {
  return root.querySelector(OPEN_OVERLAY) !== null;
}
