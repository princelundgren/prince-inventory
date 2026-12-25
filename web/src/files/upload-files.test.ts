import { afterEach, expect, test, vi } from 'vitest';
import { ApiError } from '../api/request';
import { uploadFiles } from './upload-files';

afterEach(() => vi.unstubAllGlobals());

function stubServer(answers: (() => Response)[]) {
  const fetch = vi.fn((_url: string, _init: RequestInit) => {
    const answer = answers.shift();
    return answer === undefined ? Promise.reject(new TypeError('offline')) : Promise.resolve(answer());
  });
  vi.stubGlobal('fetch', fetch);
  return fetch;
}

const stored = () => Response.json({}, { status: 201 });
const tooLarge = () =>
  Response.json({ code: 'payload_too_large', detail: 'at most 5 bytes' }, { status: 413 });

test('sends each file under its own name and type', async () => {
  const fetch = stubServer([stored, stored]);

  await uploadFiles('location', 7, [
    new File(['a'], 'a & b.png', { type: 'image/png' }),
    new File(['b'], 'notes'),
  ]);

  const sent = fetch.mock.calls.map(([url, { headers }]) => [
    url,
    new Headers(headers).get('Content-Type'),
  ]);
  expect(sent).toEqual([
    ['/api/v1/locations/7/attachments?filename=a+%26+b.png', 'image/png'],
    ['/api/v1/locations/7/attachments?filename=notes', 'application/octet-stream'],
  ]);
});

test('stops at a refused file and names it', async () => {
  const fetch = stubServer([stored, tooLarge]);
  const files = ['a', 'b', 'c', 'd'].map((name) => new File([''], name));

  const failure = await uploadFiles('item', 1, files).catch((error: unknown) => error);

  expect(failure).toEqual(
    new ApiError(413, 'payload_too_large', 'b: at most 5 bytes (files after it that were not sent: 2)'),
  );
  expect(fetch.mock.calls.map(([url]) => url)).toEqual([
    '/api/v1/items/1/attachments?filename=a',
    '/api/v1/items/1/attachments?filename=b',
  ]);
});

test('names a file whose answer was lost', async () => {
  stubServer([]);

  const sending = uploadFiles('item', 1, [new File([''], 'a')]);

  await expect(sending).rejects.toThrow(/^a: offline$/);
});
