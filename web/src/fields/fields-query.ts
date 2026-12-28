import { queryOptions } from '@tanstack/react-query';
import { listFields, listFieldValues } from '../api/generated/client';
import type { EntityType, ListFieldValuesParams } from '../api/generated/model';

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

/** Distinct values of an item custom field with counts scoped to the given filter params. */
export function scopedFieldValuesQuery(key: string, params: ListFieldValuesParams) {
  return queryOptions({
    queryKey: ['field-values', 'item', key, params],
    queryFn: ({ signal }) => listFieldValues('item', key, params, { signal }),
  });
}

function fieldsQuery(entityType: EntityType) {
  return queryOptions({
    queryKey: ['fields', entityType],
    queryFn: ({ signal }) => listFields(entityType, { signal }),
  });
}
