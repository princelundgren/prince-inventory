import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { afterEach, expect, test, vi } from 'vitest';
import type { ApiKey } from '../api/generated/model';
import { apiKeysQuery } from '../keys/keys-query';
import { ApiKeysPage } from './ApiKeysPage';

afterEach(() => vi.unstubAllGlobals());

function renderPage(keys: ApiKey[]) {
  vi.stubGlobal('window', { location: { origin: 'https://inventory.example' } });
  const queryClient = new QueryClient();
  queryClient.setQueryData(apiKeysQuery.queryKey, keys);
  const router = createMemoryRouter([{ path: '/', element: <ApiKeysPage /> }]);

  return renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

test('gives each use its server address and its page of instructions', () => {
  const markup = renderPage([]);

  const links = [...markup.matchAll(/href="(https:\/\/princeworks\.app[^"]+)"/g)].map((match) => match[1]);
  expect(links).toEqual(
    ['cli', 'ai', 'api'].map((topic) => `https://princeworks.app/inventory/support/${topic}/`),
  );
  const texts = markup.split(/<[^>]+>/);
  const addresses = texts.filter((text) => text.startsWith('https://inventory.example'));
  expect(addresses).toEqual(
    ['', '/api/v1/mcp', '/api/v1'].map((path) => `https://inventory.example${path}`),
  );
});

test('lists each key with its scope, ahead of the ways to connect', () => {
  const markup = renderPage([
    { id: 1, name: 'Backup script', scope: 'manage', created_at: '2027-01-02T10:00:00Z' },
  ]);

  expect(markup).toContain('Manage');
  const key = markup.indexOf('>Backup script<');
  expect(key).toBeGreaterThanOrEqual(0);
  expect(key).toBeLessThan(markup.indexOf('Connect something'));
});
