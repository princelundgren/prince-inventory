import { afterEach, expect, test, vi } from 'vitest';
import * as client from '../api/generated/client';
import { ApiError } from '../api/request';
import { resolveTags, saveTags } from './save-tags';
import { tagOption, type TagOption } from './tag-options';

const cable = { id: 1, name: 'cable' };
const usb = { id: 2, name: 'USB' };
const chosen = [tagOption(usb), { id: 'new', label: 'new' }];

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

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

test('creates newly typed tags once, calls onCreated, and returns sorted unique tags', async () => {
  const createTag = vi
    .spyOn(client, 'createTag')
    .mockResolvedValueOnce({ id: 10, name: 'Workshop' });
  const createdCalls: [TagOption, { id: number; name: string }][] = [];
  const typedA: TagOption = { id: 'new-1', label: ' Workshop ' };
  const typedB: TagOption = { id: 'new-2', label: 'workshop' };
  const existing = tagOption({ id: 2, name: 'cable' });

  const resolved = await resolveTags([typedA, existing, typedB], (option, tag) => {
    createdCalls.push([option, tag]);
  });

  expect(createTag).toHaveBeenCalledTimes(1);
  expect(createTag).toHaveBeenCalledWith({ name: ' Workshop ' });
  expect(createdCalls).toEqual([
    [typedA, { id: 10, name: 'Workshop' }],
    [typedB, { id: 10, name: 'Workshop' }],
  ]);
  expect(resolved).toEqual([
    { id: 2, name: 'cable' },
    { id: 10, name: 'Workshop' },
  ]);
});

test('labels tag name validation refusals so the form marks Tags instead of Name', async () => {
  vi.spyOn(client, 'createTag').mockRejectedValueOnce(
    new ApiError(422, 'validation', 'name exceeds maximum length of 256 characters (got 300)'),
  );

  await expect(resolveTags([{ id: 'long', label: 'x'.repeat(300) }])).rejects.toMatchObject({
    status: 422,
    code: 'validation',
    message: 'tag name exceeds maximum length of 256 characters (got 300)',
  });
});
