import { queryOptions } from '@tanstack/react-query';
import { listItems, searchItems } from '../api/generated/client';
import { allPages } from '../api/all-pages';
import type { ItemFilter } from './item-filter';

export const PAGE_SIZE = 50;

/** One page of the items that meet the filter. */
export function itemsQuery({ q, ...filter }: ItemFilter) {
  const params = { ...filter, limit: PAGE_SIZE };
  return queryOptions({
    queryKey: ['items', { q, ...params }],
    queryFn: ({ signal }) =>
      q === undefined ? listItems(params, { signal }) : searchItems({ q, ...params }, { signal }),
  });
}

/** Every item that meets the filter, whatever its offset. */
export function allItemsQuery({ q, offset: _, ...filter }: ItemFilter) {
  return queryOptions({
    queryKey: ['items', 'all', { q, ...filter }],
    queryFn: ({ signal }) =>
      allPages((page) => {
        const params = { ...filter, ...page };
        return q === undefined
          ? listItems(params, { signal })
          : searchItems({ q, ...params }, { signal });
      }),
  });
}
