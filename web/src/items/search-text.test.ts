import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { isTextOnlyChange, SEARCH_DELAY_MS, searchSender, withQuery } from './search-text';

describe('withQuery', () => {
  test('searches the trimmed text from the first page, keeping the other filters', () => {
    expect(withQuery({ offset: 50, tag: [1] }, '  drill ')).toEqual({
      tag: [1],
      q: 'drill',
      offset: undefined,
    });
  });

  test('has no search for blank text', () => {
    expect(withQuery({ q: 'a' }, '   ').q).toBeUndefined();
  });
});

describe('isTextOnlyChange', () => {
  test('is true when only the search and page differ', () => {
    expect(isTextOnlyChange({ tag: [1], offset: 50 }, { tag: [1], q: 'a' })).toBe(true);
  });

  test('is false when a filter differs too', () => {
    expect(isTextOnlyChange({ q: 'a' }, { q: 'ab', tag: [1] })).toBe(false);
  });
});

describe('searchSender', () => {
  let sent: string[];

  beforeEach(() => {
    vi.useFakeTimers();
    sent = [];
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  const sender = (initial = '') => searchSender(initial, (text) => sent.push(text));

  test('sends once, after the typing stops', () => {
    const search = sender();

    search.type('d');
    vi.advanceTimersByTime(SEARCH_DELAY_MS - 1);
    search.type('dr');
    vi.advanceTimersByTime(SEARCH_DELAY_MS - 1);
    expect(sent).toEqual([]);

    vi.advanceTimersByTime(1);
    expect(sent).toEqual(['dr']);
  });

  test('sends a cleared box and a submitted one at once', () => {
    const search = sender('drill');

    search.type('');
    search.submit('saw');

    expect(sent).toEqual(['', 'saw']);
  });

  test('does not send the search the list already shows', () => {
    const search = sender('drill');

    search.type('drill ');
    vi.runAllTimers();
    search.submit('drill');

    expect(sent).toEqual([]);
  });

  test('drops the waiting text when another search arrives', () => {
    const search = sender();

    search.type('dr');
    expect(search.follow('saw')).toBe(true);
    vi.runAllTimers();

    expect(sent).toEqual([]);
  });

  test('keeps the draft when its own search arrives', () => {
    const search = sender();

    search.submit('drill ');

    expect(search.follow('drill')).toBe(false);
  });

  test('takes a search it sent before, once another one has been shown', () => {
    const search = sender();
    search.submit('drill');

    expect(search.follow('')).toBe(true);
    expect(search.follow('drill')).toBe(true);
  });

  test('sends nothing once cancelled', () => {
    const search = sender();

    search.type('drill');
    search.cancel();
    vi.runAllTimers();

    expect(sent).toEqual([]);
  });
});
