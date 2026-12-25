import { QueryClient } from '@tanstack/react-query';
import { afterEach, expect, test, vi } from 'vitest';
import type { ItemFilter } from './item-filter';
import { allItemsQuery } from './items-query';

afterEach(() => vi.unstubAllGlobals());

async function requestsFor(filter: ItemFilter) {
  const requests: string[] = [];
  vi.stubGlobal('fetch', (url: string) => {
    requests.push(url);
    return Promise.resolve(Response.json({ items: [{ id: requests.length }], total: 2 }));
  });
  await new QueryClient().fetchQuery(allItemsQuery(filter));
  return requests;
}

test('reads every page of the list from its start, whatever page the filter is on', async () => {
  expect(await requestsFor({ location: 3, offset: 50 })).toEqual([
    '/api/v1/items?location=3&limit=200&offset=0',
    '/api/v1/items?location=3&limit=200&offset=1',
  ]);
});

test('searches when the filter has a search', async () => {
  expect(await requestsFor({ q: 'drill', offset: 50 })).toEqual([
    '/api/v1/search?q=drill&limit=200&offset=0',
    '/api/v1/search?q=drill&limit=200&offset=1',
  ]);
});
