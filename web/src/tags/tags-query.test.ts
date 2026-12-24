import { afterEach, expect, test, vi } from 'vitest';
import { allTags } from './tags-query';

afterEach(() => vi.unstubAllGlobals());

test('reads every page of tags', async () => {
  const stored = Array.from({ length: 450 }, (_, id) => ({ id, name: `tag ${id}` }));
  const fetch = vi.fn((url: string) => {
    const params = new URL(url, 'http://localhost').searchParams;
    const [limit, offset] = [Number(params.get('limit')), Number(params.get('offset'))];
    const items = stored.slice(offset, offset + limit);
    return Promise.resolve(Response.json({ items, total: stored.length, limit, offset }));
  });
  vi.stubGlobal('fetch', fetch);

  expect(await allTags(new AbortController().signal)).toEqual(stored);
  expect(fetch).toHaveBeenCalledTimes(3);
});
