import { queryOptions } from '@tanstack/react-query';
import { getItem, listItemTags } from '../api/generated/client';

export function itemQuery(id: number) {
  return queryOptions({
    queryKey: ['item', id],
    queryFn: ({ signal }) => getItem(id, { signal }),
  });
}

export function itemTagsQuery(id: number) {
  return queryOptions({
    queryKey: ['item', id, 'tags'],
    queryFn: ({ signal }) => listItemTags(id, { signal }),
  });
}
