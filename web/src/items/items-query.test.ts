import { QueryClient } from '@tanstack/react-query';
import { afterEach, expect, test, vi } from 'vitest';
import type { ItemFilter } from './item-filter';
import { allItemsQuery, itemsQuery } from './items-query';
import { GALLERY_PAGE_SIZE } from './items-view';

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

async function pageRequestFor(filter: ItemFilter, pageSize?: number) {
  const requests: string[] = [];
  vi.stubGlobal('fetch', (url: string) => {
    requests.push(url);
    return Promise.resolve(Response.json({ items: [], total: 0, limit: pageSize ?? 50, offset: 0 }));
  });
  await new QueryClient().fetchQuery(itemsQuery(filter, pageSize));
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

test('uses 50 per page by default and supports the 48-item gallery page size', async () => {
  expect(await pageRequestFor({ location: 3 })).toEqual(['/api/v1/items?location=3&limit=50']);
  expect(await pageRequestFor({ location: 3 }, GALLERY_PAGE_SIZE)).toEqual([
    '/api/v1/items?location=3&limit=48',
  ]);
  expect(await pageRequestFor({ q: 'drill', offset: 48 }, GALLERY_PAGE_SIZE)).toEqual([
    '/api/v1/search?q=drill&offset=48&limit=48',
  ]);
});

test('asks for items by their properties', async () => {
  const [request] = await pageRequestFor({ name: 'saw', quantity_max: 0, created_to: '2027-01-02' });

  expect(request).toContain('name=saw');
  expect(request).toContain('quantity_max=0');
  expect(request).toContain('created_before=2027-01-0');
  expect(request).not.toContain('created_to');
});
