import { queryOptions } from '@tanstack/react-query';
import { listFields } from '../api/generated/client';
import type { EntityType } from '../api/generated/model';

/** The custom fields of items, in the order they are shown in. */
export const itemFieldsQuery = fieldsQuery('item');

/** The custom fields of locations, in the order they are shown in. */
export const locationFieldsQuery = fieldsQuery('location');

function fieldsQuery(entityType: EntityType) {
  return queryOptions({
    queryKey: ['fields', entityType],
    queryFn: ({ signal }) => listFields(entityType, { signal }),
  });
}
