import { queryOptions } from '@tanstack/react-query';
import { listFields } from '../api/generated/client';

/** The custom fields of items, in the order they are shown in. */
export const itemFieldsQuery = queryOptions({
  queryKey: ['fields', 'item'],
  queryFn: ({ signal }) => listFields('item', { signal }),
});
