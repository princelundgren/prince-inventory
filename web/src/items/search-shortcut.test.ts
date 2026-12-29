import { expect, test } from 'vitest';
import {
  FOCUS_SEARCH_STATE,
  isOverlayOpen,
  searchAddress,
  wantsSearchFocus,
} from './search-shortcut';

test('a new navigation that asks for the search gets it', () => {
  expect(wantsSearchFocus(FOCUS_SEARCH_STATE, 'PUSH')).toBe(true);
  expect(wantsSearchFocus(FOCUS_SEARCH_STATE, 'REPLACE')).toBe(true);
});

test('going back or reloading does not take the focus to the search again', () => {
  expect(wantsSearchFocus(FOCUS_SEARCH_STATE, 'POP')).toBe(false);
});

test('a navigation without the request leaves the focus alone', () => {
  expect(wantsSearchFocus(null, 'PUSH')).toBe(false);
  expect(wantsSearchFocus({ deleted: true }, 'PUSH')).toBe(false);
});

test('the shortcut keeps the filters of the open list', () => {
  expect(searchAddress('/', '?q=drill&archived=include')).toBe('/?q=drill&archived=include');
});

test('the shortcut goes to the unfiltered list from another page', () => {
  expect(searchAddress('/items/4', '')).toBe('/');
});

test('the shortcut goes to the unfiltered list from a list that cannot be shown', () => {
  expect(searchAddress('/', '?archived=bogus')).toBe('/');
});

test('the shortcut waits while something is open over the page', () => {
  expect(isOverlayOpen({ querySelector: () => ({}) as Element })).toBe(true);
  expect(isOverlayOpen({ querySelector: () => null })).toBe(false);
});
