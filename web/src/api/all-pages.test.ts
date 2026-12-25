import { expect, test, vi } from 'vitest';
import { allPages } from './all-pages';

test('reads every page', async () => {
  const stored = Array.from({ length: 450 }, (_, id) => id);
  const read = vi.fn(({ limit, offset }: { limit: number; offset: number }) =>
    Promise.resolve({ items: stored.slice(offset, offset + limit), total: stored.length }),
  );

  expect(await allPages(read)).toEqual(stored);
  expect(read).toHaveBeenCalledTimes(3);
});

test('stops at an empty page, whatever the total says', async () => {
  const read = vi
    .fn()
    .mockResolvedValueOnce({ items: [1], total: 2 })
    .mockResolvedValueOnce({ items: [], total: 2 });

  expect(await allPages(read)).toEqual([1]);
});
