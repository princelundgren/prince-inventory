import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { MemoryRouter } from 'react-router';
import { expect, test } from 'vitest';
import type { Location } from '../api/generated/model';
import { ItemTags } from '../items/ItemTags';
import { locationQuery, locationsQuery } from '../locations/locations-query';
import { WhereCard } from '../locations/WhereCard';
import { RecordPage } from './RecordPage';

function drawer(primary_image_id: number | null): Location {
  return {
    id: 2,
    name: 'Drawer',
    parent_id: 1,
    primary_image_id,
    description: '',
    extra: {},
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
  };
}

function render(page: ReactNode, location = drawer(null)): string {
  const client = new QueryClient();
  client.setQueryData(locationsQuery.queryKey, [
    { id: 1, name: 'Garage', children: [{ id: 2, name: 'Drawer', children: [] }] },
  ]);
  client.setQueryData(locationQuery(2).queryKey, location);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <MemoryRouter>{page}</MemoryRouter>
    </QueryClientProvider>,
  );
}

test('puts the gallery before the title and summary, and the rest after both', () => {
  const html = render(
    <RecordPage title="Drill" overview={{ gallery: <p>gallery</p>, summary: <p>summary</p> }}>
      <p>comments</p>
    </RecordPage>,
  );

  const order = ['>gallery<', '<h1', '>summary<', '>comments<'].map((part) => html.indexOf(part));
  expect(order).not.toContain(-1);
  expect(order).toEqual([...order].sort((a, b) => a - b));
});

test('shows where a record is as the location’s picture and a way to its page', () => {
  const html = render(<WhereCard locationId={2} />, drawer(7));

  expect(html).toContain('/attachments/7/thumbnail?size=sm');
  expect(html).toContain('aria-label="View picture of Drawer"');
  expect(html).toContain('href="/locations/1"');
  expect(html).toContain('href="/locations/2"');
});

test('shows where a record is without a picture when the location has none', () => {
  const html = render(<WhereCard locationId={2} />);

  expect(html).not.toContain('<img');
  expect(html).toContain('href="/locations/2"');
});

test('shows an item’s tags as chips, without the field until it is asked for', () => {
  const html = render(<ItemTags itemId={1} tags={[{ id: 3, name: 'tools' }]} />);

  expect(html).toContain('>tools<');
  expect(html).toContain('aria-label="Add or remove tags"');
  expect(html).not.toContain('<input');
});
