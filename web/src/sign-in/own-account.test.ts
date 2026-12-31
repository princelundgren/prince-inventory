import { QueryClient } from '@tanstack/react-query';
import { afterEach, expect, test, vi } from 'vitest';
import { ApiError } from '../api/request';
import { sessionQuery } from '../api/session';
import {
  changeOwnPassword,
  isMismatch,
  nameProblem,
  newPasswordProblem,
  renameMyself,
} from './own-account';

function stubFetch(status: number, body?: unknown) {
  const fetch = vi.fn(async (_url: string, _init: RequestInit) =>
    body === undefined ? new Response(null, { status }) : Response.json(body, { status }),
  );
  vi.stubGlobal('fetch', fetch);
  return fetch;
}

function withComments(): QueryClient {
  const queryClient = new QueryClient();
  queryClient.setQueryData(sessionQuery.queryKey, { state: 'signed_in', passkeys: false, name_needed: false });
  queryClient.setQueryData(['comments', 'item', 1], ['by the old name']);
  return queryClient;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

test('sends a code with a password change only when one was entered', async () => {
  const fetch = stubFetch(204);

  await changeOwnPassword('old password', 'new password', '');
  await changeOwnPassword('old password', 'new password', '123456');

  const sent = fetch.mock.calls.map(([, init]) => JSON.parse(init.body as string));
  const change = { password: 'old password', new_password: 'new password' };
  expect(sent).toEqual([change, { ...change, code: '123456' }]);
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

test('puts a refused name or new password at its own field', () => {
  const name = new ApiError(422, 'validation', 'name cannot be empty');
  const password = new ApiError(422, 'validation', 'a password must have at least 12 characters');

  expect(nameProblem(name)).toBe('The name cannot be empty.');
  expect(newPasswordProblem(name)).toBeUndefined();
  expect(newPasswordProblem(password)).toBe('A password must have at least 12 characters.');
  expect(nameProblem(password)).toBeUndefined();
});

test('says the passwords differ once it cannot be unfinished typing', () => {
  expect(isMismatch('new password', 'new pass', false)).toBe(false);
  expect(isMismatch('new password', 'new pass', true)).toBe(true);
  expect(isMismatch('new password', 'now', false)).toBe(true);
  expect(isMismatch('new password', 'new password', true)).toBe(false);
});
