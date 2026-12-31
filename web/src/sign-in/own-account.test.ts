import { QueryClient } from '@tanstack/react-query';
import { afterEach, expect, test, vi } from 'vitest';
import { ApiError } from '../api/request';
import { sessionQuery } from '../api/session';
import { nameProblem, renameMyself } from './own-account';

function stubFetch(status: number, body?: unknown) {
  const fetch = vi.fn(async (_url: string, _init: RequestInit) =>
    body === undefined ? new Response(null, { status }) : Response.json(body, { status }),
  );
  vi.stubGlobal('fetch', fetch);
  return fetch;
}

function withComments(): QueryClient {
  const queryClient = new QueryClient();
  queryClient.setQueryData(sessionQuery.queryKey, { state: 'signed_in', passkeys: false });
  queryClient.setQueryData(['comments', 'item', 1], ['by the old name']);
  return queryClient;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

test('drops what was read under the old name once renamed', async () => {
  stubFetch(200, { id: 1, name: 'Bo' });
  const queryClient = withComments();

  await renameMyself(queryClient, 'Bo');

  expect(queryClient.getQueryData(['comments', 'item', 1])).toBeUndefined();
});

test('keeps the data when the rename is refused, and says why at the name', async () => {
  stubFetch(409, { code: 'conflict', detail: "a person named 'Bo' already exists" });
  const queryClient = withComments();

  const refusal = await renameMyself(queryClient, 'Bo').catch((error: Error) => error);

  expect(nameProblem(refusal as Error)).toContain('Another person has this name');
  expect(queryClient.getQueryData(['comments', 'item', 1])).toEqual(['by the old name']);
});

test('puts a refused name at its own field', () => {
  const name = new ApiError(422, 'validation', 'name cannot be empty');

  expect(nameProblem(name)).toBe('The name cannot be empty.');
});
