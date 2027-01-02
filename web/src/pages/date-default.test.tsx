import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { FieldDefinition, Item, Location } from '../api/generated/model';
import { itemFieldsQuery, locationFieldsQuery } from '../fields/fields-query';
import { itemQuery, itemTagsQuery } from '../items/item-query';
import { locationQuery, locationsQuery } from '../locations/locations-query';
import { tagsQuery } from '../tags/tags-query';
import { EditFieldPage } from './FieldFormPage';
import { EditItemPage, NewItemPage } from './ItemFormPage';
import { EditLocationPage, NewLocationPage } from './LocationFormPage';

// A static render fetches nothing, so the data put in the cache stands for a fresh answer.
vi.mock('./form-data', async (actual) => ({
  ...(await actual<typeof import('./form-data')>()),
  isCurrent: (query: { isSuccess: boolean }) => query.isSuccess,
}));

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2027, 0, 5, 23, 30));
});
afterEach(() => {
  vi.useRealTimers();
});

function bought(default_value: string | null): FieldDefinition {
  return {
    entity_type: 'item',
    key: 'bought',
    name: 'Bought',
    field_type: 'date',
    unit: null,
    default_value,
    choices: [],
    multi_choice: false,
    sort_order: 0,
  };
}

const ITEM: Item = {
  id: 1,
  code: '0000000001',
  name: 'Drill',
  description: '',
  quantity: 1,
  location_id: null,
  extra: {},
  archived: false,
  image_ids: [],
  primary_image_id: null,
  picture: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

const LOCATION: Location = {
  id: 1,
  name: 'Shed',
  description: '',
  parent_id: null,
  extra: {},
  primary_image_id: null,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

function render(path: string, address: string, page: React.ReactNode, field: FieldDefinition) {
  const client = new QueryClient();
  client.setQueryData(itemFieldsQuery.queryKey, [field]);
  client.setQueryData(locationFieldsQuery.queryKey, [{ ...field, entity_type: 'location' }]);
  client.setQueryData(locationQuery(1).queryKey, LOCATION);
  client.setQueryData(locationsQuery.queryKey, []);
  client.setQueryData(tagsQuery.queryKey, []);
  client.setQueryData(itemQuery(1).queryKey, ITEM);
  client.setQueryData(itemTagsQuery(1).queryKey, []);
  const router = createMemoryRouter([{ path, element: page }], { initialEntries: [address] });
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const newItem = (field: FieldDefinition) => render('/new', '/new', <NewItemPage />, field);

const editField = (field: FieldDefinition) =>
  render('/:key', '/bought', <EditFieldPage entityType="item" />, field);

test('starts a new item with the local date where the default is today', () => {
  const html = newItem(bought('today'));

  expect(html).toContain('2027-01-05');
  expect(html).toContain('Left empty, it gets today’s date.');
});

test('leaves a new item’s date empty where the default is a fixed date', () => {
  const html = newItem(bought('2026-03-04'));

  expect(html).not.toContain('2027-01-05');
  expect(html).toContain('Left empty, it gets 2026-03-04.');
});

test('never fills in the date of a stored item', () => {
  const html = render('/:id', '/1', <EditItemPage />, bought('today'));

  expect(html).toContain('Bought');
  expect(html).not.toContain('2027-01-05');
});

test.each([null, 'today'])('offers only the checkbox for a date default of %s', (stored) => {
  const html = editField(bought(stored));

  expect(html).toContain('Fill in today’s date');
  expect(html).not.toContain('Default for new items');
  expect(/<input[^>]*type="checkbox"[^>]*checked/.test(html)).toBe(stored === 'today');
});

test('keeps showing the fixed date a field already defaults to', () => {
  const html = editField(bought('2026-03-04'));

  expect(html).toContain('Fill in today’s date');
  expect(html).toContain('Default for new items');
  expect(html).toContain('2026-03-04');
});

test('starts a new location with the local date where the default is today', () => {
  const html = render('/new', '/new', <NewLocationPage />, bought('today'));

  expect(html).toContain('2027-01-05');
});

test('never fills in the date of a stored location', () => {
  const html = render('/:id', '/1', <EditLocationPage />, bought('today'));

  expect(html).toContain('Bought');
  expect(html).not.toContain('2027-01-05');
});
