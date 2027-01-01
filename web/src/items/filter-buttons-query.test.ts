import { MutationObserver, QueryClient, QueryObserver } from '@tanstack/react-query';
import { afterEach, expect, test, vi } from 'vitest';
import type { FilterButtons } from '../api/generated/model';
import { filterButtonsQuery, latestChoice, saveFilterButtons } from './filter-buttons-query';

afterEach(() => {
  vi.unstubAllGlobals();
});

/**
 * A server that stores what is put. It fails the puts in `failing`, and answers put number
 * `held.put` only after `held.until`.
 */
function stubServer(failing: number[] = [], held?: { put: number; until: Promise<void> }) {
  let stored: FilterButtons = { filters: null };
  const requests: string[] = [];
  let puts = 0;
  vi.stubGlobal('fetch', async (_url: string, init: RequestInit) => {
    requests.push(init.method ?? 'GET');
    if (init.method === 'PUT') {
      puts += 1;
      const put = puts;
      if (put === held?.put) {
        await held.until;
      }
      if (failing.includes(put)) {
        return new Response('{}', { status: 500 });
      }
      stored = JSON.parse(String(init.body)) as FilterButtons;
    }
    return Response.json(stored);
  });
  return requests;
}

function client() {
  const queryClient = new QueryClient();
  queryClient.setQueryData(filterButtonsQuery.queryKey, { filters: null });
  const failures: Error[] = [];
  const options = saveFilterButtons(queryClient, (error) => failures.push(error));
  const save = (filters: string[]) => new MutationObserver(queryClient, options).mutate({ filters });
  return { queryClient, failures, save };
}

test('a save waits for the one before it, and the next pin starts from the last', async () => {
  let release = () => {};
  const requests = stubServer([], {
    put: 1,
    until: new Promise<void>((resolve) => (release = resolve)),
  });
  const { queryClient, save } = client();
  const saves = [save(['tag']), save(['tag', 'archived'])];
  expect(latestChoice(queryClient)).toEqual({ filters: ['tag', 'archived'] });
  await vi.waitFor(() => expect(requests).toEqual(['PUT']));

  release();
  await Promise.all(saves);

  expect(requests).toEqual(['PUT', 'PUT']);
  expect(latestChoice(queryClient)).toEqual({ filters: ['tag', 'archived'] });
});

test('a failed save is reported and what is stored is read again', async () => {
  const requests = stubServer([1]);
  const { queryClient, failures, save } = client();
  queryClient.setQueryData(filterButtonsQuery.queryKey, { filters: ['archived'] });
  const unsubscribe = new QueryObserver(queryClient, {
    ...filterButtonsQuery,
    staleTime: Infinity,
  }).subscribe(() => {});

  await expect(save(['tag'])).rejects.toThrow();

  expect(failures).toHaveLength(1);
  await vi.waitFor(() => expect(latestChoice(queryClient)).toEqual({ filters: null }));
  expect(requests).toEqual(['PUT', 'GET']);
  unsubscribe();
});

test('a failed save does not stay chosen while what is stored is read', async () => {
  vi.stubGlobal('fetch', (_url: string, init: RequestInit) =>
    init.method === 'PUT'
      ? Promise.resolve(new Response('{}', { status: 500 }))
      : new Promise<Response>(() => {}),
  );
  const { queryClient, save } = client();
  const unsubscribe = new QueryObserver(queryClient, {
    ...filterButtonsQuery,
    staleTime: Infinity,
  }).subscribe(() => {});

  await expect(save(['tag'])).rejects.toThrow();

  expect(latestChoice(queryClient)).toEqual({ filters: null });
  unsubscribe();
});
