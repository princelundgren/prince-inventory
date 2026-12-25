import { QueryClient, QueryObserver } from '@tanstack/react-query';
import { expect, test } from 'vitest';
import { ApiError } from './request';
import { sessionQuery } from './session';
import { isShowingOldData, readAgain, writeFailure } from './use-write';

test('says that a refused write was not done', () => {
  expect(writeFailure(new ApiError(404, 'not_found', 'no item 7'))).toBe('Not changed: no item 7');
});

test.each([
  new ApiError(500, 'internal', 'out of disk'),
  new ApiError(408, null, 'too slow'),
  new TypeError('Failed to fetch'),
])('says that a write may have been done after %s', (error) => {
  expect(writeFailure(error)).toContain('may have been made');
});

test('reads everything again except the session', async () => {
  const queryClient = new QueryClient();
  const keys = [sessionQuery.queryKey, ['item', 1], ['items', {}], ['locations']];
  keys.forEach((key) => queryClient.setQueryData(key, {}));

  await readAgain(queryClient);

  expect(keys.map((key) => queryClient.getQueryState(key)?.isInvalidated)).toEqual([
    false,
    true,
    true,
    true,
  ]);
});

const ITEM_KEY = ['item', 1];

test.each([
  [ITEM_KEY, new TypeError('Failed to fetch'), true],
  [ITEM_KEY, new ApiError(404, 'not_found', 'no item 1'), false],
  [sessionQuery.queryKey, new TypeError('Failed to fetch'), false],
])('knows whether %j is old data after %s', async (queryKey, error, isOld) => {
  const queryClient = new QueryClient();
  queryClient.setQueryData(queryKey, {});
  const queryFn = () => Promise.reject(error);
  const observer = new QueryObserver<unknown>(queryClient, { queryKey, queryFn, retry: false });
  const hide = observer.subscribe(() => {});

  await observer.refetch();

  expect(isShowingOldData(queryClient)).toBe(isOld);
  hide();
  expect(isShowingOldData(queryClient)).toBe(false);
});
