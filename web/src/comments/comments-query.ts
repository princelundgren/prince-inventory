import { queryOptions } from '@tanstack/react-query';
import { allPages } from '../api/all-pages';
import { listItemComments, listLocationComments } from '../api/generated/client';
import type { EntityType } from '../api/generated/model';

/** The comments of an item or a location, oldest first. */
export function commentsQuery(entityType: EntityType, id: number) {
  const list = entityType === 'item' ? listItemComments : listLocationComments;
  return queryOptions({
    queryKey: [entityType, id, 'comments'],
    queryFn: ({ signal }) => allPages((page) => list(id, page, { signal })),
  });
}
