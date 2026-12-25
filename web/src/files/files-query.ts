import { queryOptions } from '@tanstack/react-query';
import { allPages } from '../api/all-pages';
import { listItemAttachments, listLocationAttachments } from '../api/generated/client';
import type { EntityType } from '../api/generated/model';

/** The files of an item or a location, oldest first. */
export function filesQuery(entityType: EntityType, id: number) {
  const list = entityType === 'item' ? listItemAttachments : listLocationAttachments;
  return queryOptions({
    queryKey: [entityType, id, 'files'],
    queryFn: ({ signal }) => allPages((page) => list(id, page, { signal })),
  });
}

export function contentAddress(attachmentId: number): string {
  return `/api/v1/attachments/${attachmentId}/content`;
}
