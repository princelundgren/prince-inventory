import { QueryObserver, type QueryClient } from '@tanstack/react-query';
import { afterEach, expect, test, vi } from 'vitest';
import { createQueryClient } from './query-client';
import { ApiError } from './request';
import { renewSession, sessionQuery } from './session';

let stopWatching = () => {};

/** A signed-in app that holds data, with the session watched as `SessionGate` does. */
function signedInWithItems(): QueryClient {
  const queryClient = createQueryClient();
  queryClient.setQueryData(sessionQuery.queryKey, { state: 'signed_in', passkeys: false, name_needed: false });
  queryClient.setQueryData(['items'], ['drill']);
  stopWatching = new QueryObserver(queryClient, sessionQuery).subscribe(() => {});
  return queryClient;
}

function stubFetch(answer: () => Promise<Response>) {
  const fetch = vi.fn(answer);
  vi.stubGlobal('fetch', fetch);
  return fetch;
}

function sessionState(queryClient: QueryClient) {
  return queryClient.getQueryData(sessionQuery.queryKey)?.state;
}

async function failRead(queryClient: QueryClient, error: Error) {
  await queryClient.prefetchQuery({ queryKey: ['tags'], queryFn: () => Promise.reject(error) });
}

async function failWrite(queryClient: QueryClient, error: Error) {
  const write = queryClient
    .getMutationCache()
    .build(queryClient, { mutationFn: () => Promise.reject(error) });
  await expect(write.execute(undefined)).rejects.toBe(error);
}

afterEach(() => {
  stopWatching();
  vi.unstubAllGlobals();
});

test('drops the data before the server has answered', () => {
  stubFetch(() => new Promise(() => {}));
  const queryClient = signedInWithItems();

  void renewSession(queryClient);

  expect(queryClient.getQueryData(['items'])).toBeUndefined();
  expect(sessionState(queryClient)).toBeUndefined();
});

test('does not take the answer of an earlier session request', async () => {
  let answerEarlier = (_: Response) => {};
  const fetch = stubFetch(() => new Promise((resolve) => (answerEarlier = resolve)));
  const queryClient = signedInWithItems();
  const earlier = renewSession(queryClient);
  fetch.mockImplementation(async () => Response.json({ state: 'signed_in', passkeys: false, name_needed: false }));

  await renewSession(queryClient);
  answerEarlier(Response.json({ state: 'signed_out', passkeys: false, name_needed: false }));
  await earlier;

  expect(sessionState(queryClient)).toBe('signed_in');
});

test.each([
  ['read', 401, 'unauthenticated', failRead],
  ['write', 401, 'unauthenticated', failWrite],
  ['write', 409, 'setup_required', failWrite],
  ['write', 409, 'already_set_up', failWrite],
])('asks for the session after a %s refused with %i %s', async (_, status, code, fail) => {
  stubFetch(async () => Response.json({ state: 'signed_out', passkeys: false, name_needed: false }));
  const queryClient = signedInWithItems();

  await fail(queryClient, new ApiError(status, code, ''));

  await vi.waitFor(() => expect(sessionState(queryClient)).toBe('signed_out'));
  expect(queryClient.getQueryData(['items'])).toBeUndefined();
});

test('a wrong password does not ask for the session', async () => {
  const fetch = stubFetch(async () => Response.json({ state: 'signed_out', passkeys: false, name_needed: false }));
  const queryClient = signedInWithItems();

  await failWrite(queryClient, new ApiError(401, 'wrong_password', ''));

  expect(fetch).not.toHaveBeenCalled();
  expect(queryClient.getQueryData(['items'])).toEqual(['drill']);
});
