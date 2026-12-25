import { afterEach, expect, test, vi } from 'vitest';
import { saveTags } from './save-tags';
import { tagOption } from './tag-options';

const cable = { id: 1, name: 'cable' };
const usb = { id: 2, name: 'USB' };
const chosen = [tagOption(usb), { id: 'new', label: 'new' }];

afterEach(() => vi.unstubAllGlobals());

function answerCreateWith(answer: () => Response) {
  const requests: string[] = [];
  vi.stubGlobal('fetch', (url: string, { method }: RequestInit) => {
    requests.push(`${method} ${url}`);
    return Promise.resolve(method === 'POST' ? answer() : new Response(null, { status: 204 }));
  });
  return requests;
}

test('creates a tag before it changes those of the item', async () => {
  const requests = answerCreateWith(() => Response.json({ id: 3, name: 'new' }, { status: 201 }));

  await saveTags(7, [cable], chosen);

  expect(requests).toEqual([
    'POST /api/v1/tags',
    'PUT /api/v1/items/7/tags/2',
    'PUT /api/v1/items/7/tags/3',
    'DELETE /api/v1/items/7/tags/1',
  ]);
});

test('leaves the item as it was when a new tag is refused', async () => {
  const refusal = { code: 'conflict', detail: "a tag named 'new' already exists" };
  const requests = answerCreateWith(() => Response.json(refusal, { status: 409 }));

  await expect(saveTags(7, [cable], chosen)).rejects.toThrow(refusal.detail);
  expect(requests).toEqual(['POST /api/v1/tags']);
});
