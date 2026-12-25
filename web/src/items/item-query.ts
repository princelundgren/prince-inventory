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
    // On a phone, tags are chosen in a sheet and then compared with these. If these changed while
    // it is open, saving would undo what was changed elsewhere.
    refetchOnWindowFocus: false,
  });
}
