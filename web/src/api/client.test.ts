import { afterEach, expect, test, vi } from 'vitest';
import { deleteItem, getField, listItems } from './generated/client';
import { shouldRetry } from './query-client';
import { ApiError } from './request';

function problemAnswer(status: number, body: string): Response {
  return new Response(body, { status, headers: { 'Content-Type': 'application/problem+json' } });
}

function answerWith(response: Response) {
  const fetch = vi.fn<typeof globalThis.fetch>().mockResolvedValue(response);
  vi.stubGlobal('fetch', fetch);
  return fetch;
}

afterEach(() => vi.unstubAllGlobals());

test('repeats a filter that has several values', async () => {
  const fetch = answerWith(Response.json({}));

  await listItems({ tag: [1, 2], field: ['voltage=12', 'note=a=b&c'] });

  expect(fetch.mock.calls[0]?.[0]).toBe(
    '/api/v1/items?tag=1&tag=2&field=voltage%3D12&field=note%3Da%3Db%26c',
  );
});

test('escapes text in a path', async () => {
  const fetch = answerWith(Response.json({}));

  await getField('item', '../items/5');

  expect(fetch.mock.calls[0]?.[0]).toBe('/api/v1/fields/item/..%2Fitems%2F5');
});

test('returns the body of a success', async () => {
  const page = { items: [], total: 0, limit: 50, offset: 0 };
  answerWith(Response.json(page));

  await expect(listItems()).resolves.toEqual(page);
});

test('returns nothing for an answer without a body', async () => {
  answerWith(new Response(null, { status: 204 }));

  await expect(deleteItem(1)).resolves.toBeUndefined();
});

test('throws the code and detail of a refusal', async () => {
  const problem = { type: 'about:blank', title: 'Not Found', status: 404, detail: 'no tag 7', code: 'not_found' };
  answerWith(problemAnswer(404, JSON.stringify(problem)));

  await expect(listItems({ tag: [7] })).rejects.toMatchObject({
    name: 'ApiError',
    status: 404,
    code: 'not_found',
    message: 'no tag 7',
  });
});

test('throws the status of an error page that a proxy sent', async () => {
  answerWith(new Response('<html>', { status: 502, headers: { 'Content-Type': 'text/html' } }));

  await expect(listItems()).rejects.toMatchObject({ status: 502, code: null });
});

test('throws the status of a problem without a code', async () => {
  answerWith(problemAnswer(502, '{"title": "Bad Gateway", "status": 502}'));

  await expect(listItems()).rejects.toMatchObject({
    status: 502,
    code: null,
    message: 'The server answered with status 502',
  });
});

test('keeps the status of a refusal that was cut short', async () => {
  answerWith(problemAnswer(404, '{"code": "not_f'));

  await expect(listItems()).rejects.toMatchObject({ status: 404, code: null });
});

test('retries a failure up to three times, but never a lasting refusal', () => {
  expect(shouldRetry(0, new ApiError(401, 'unauthenticated', ''))).toBe(false);
  expect(shouldRetry(0, new ApiError(422, 'invalid', ''))).toBe(false);
  expect(shouldRetry(2, new ApiError(408, null, ''))).toBe(true);
  expect(shouldRetry(2, new ApiError(429, null, ''))).toBe(true);
  expect(shouldRetry(2, new ApiError(503, 'busy', ''))).toBe(true);
  expect(shouldRetry(2, new TypeError('Failed to fetch'))).toBe(true);
  expect(shouldRetry(3, new TypeError('Failed to fetch'))).toBe(false);
});
