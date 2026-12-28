import { queryOptions } from '@tanstack/react-query';
import { listFields, listFieldValues } from '../api/generated/client';
import type { EntityType } from '../api/generated/model';

/** The custom fields of items, in the order they are shown in. */
export const itemFieldsQuery = fieldsQuery('item');

/** The custom fields of locations, in the order they are shown in. */
export const locationFieldsQuery = fieldsQuery('location');

/** Previously stored values of a custom field, most used first. */
export function fieldValuesQuery(entityType: EntityType, key: string) {
  return queryOptions({
    queryKey: ['field-values', entityType, key],
    queryFn: ({ signal }) => listFieldValues(entityType, key, undefined, { signal }),
  });
}

function fieldsQuery(entityType: EntityType) {
  return queryOptions({
    queryKey: ['fields', entityType],
    queryFn: ({ signal }) => listFields(entityType, { signal }),
  });
}
