import { queryOptions } from '@tanstack/react-query';
import { allPages } from '../api/all-pages';
import { listTagCounts, listTags } from '../api/generated/client';
import type { ListTagCountsParams } from '../api/generated/model';

/** Every tag, however many pages the server has. */
export const tagsQuery = queryOptions({
  queryKey: ['tags'],
  queryFn: ({ signal }) => allPages((page) => listTags(page, { signal })),
});

/** Tags used by matching items with their item counts, most used first. */
export function tagCountsQuery(params: ListTagCountsParams) {
  return queryOptions({
    queryKey: ['tag-counts', params],
    queryFn: ({ signal }) => listTagCounts(params, { signal }),
  });
}
