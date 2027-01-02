import { keepPreviousData, queryOptions } from '@tanstack/react-query';
import { allPages } from '../api/all-pages';
import { itemRanges, listItems, searchItems } from '../api/generated/client';
import { apiFilter } from './days';
import { disjunctiveFilterParams } from './facet-options';
import type { ItemFilter } from './item-filter';
import { LIST_PAGE_SIZE } from './items-view';

/** One page of the items that meet the filter. */
export function itemsQuery({ q, ...filter }: ItemFilter, pageSize = LIST_PAGE_SIZE) {
  const params = { ...apiFilter(filter), limit: pageSize };
  return queryOptions({
    queryKey: ['items', { q, ...params }],
    queryFn: ({ signal }) =>
      q === undefined ? listItems(params, { signal }) : searchItems({ q, ...params }, { signal }),
    // The shown items stay while those of a changed filter load.
    placeholderData: keepPreviousData,
  });
}

/** Where a property of the items ends, under every filter but its own. */
export function itemRangesQuery(filter: ItemFilter, property: 'quantity' | 'created' | 'updated') {
  const params = disjunctiveFilterParams(filter, { kind: 'property', property });
  return queryOptions({
    queryKey: ['items', 'ranges', params],
    queryFn: ({ signal }) => itemRanges(params, { signal }),
    placeholderData: keepPreviousData,
  });
}

/** Every item that meets the filter, whatever its offset. */
export function allItemsQuery({ q, offset: _, ...rest }: ItemFilter) {
  const filter = apiFilter(rest);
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
