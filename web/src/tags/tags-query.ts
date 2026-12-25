import { queryOptions } from '@tanstack/react-query';
import { allPages } from '../api/all-pages';
import { listTags } from '../api/generated/client';

/** Every tag, however many pages the server has. */
export const tagsQuery = queryOptions({
  queryKey: ['tags'],
  queryFn: ({ signal }) => allPages((page) => listTags(page, { signal })),
});
