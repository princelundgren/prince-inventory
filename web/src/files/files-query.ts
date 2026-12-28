import { queryOptions } from '@tanstack/react-query';
import { allPages } from '../api/all-pages';
import { listItemAttachments, listLocationAttachments } from '../api/generated/client';
import type { EntityType } from '../api/generated/model';

let attachmentUrlResolver: ((attachmentId: number) => string) | null = null;

/** Registers a URL resolver used by static builds (`VITE_DEMO=1`). */
export function registerAttachmentUrlResolver(resolver: (attachmentId: number) => string): void {
  attachmentUrlResolver = resolver;
}

/** The files of an item or a location, oldest first. */
export function filesQuery(entityType: EntityType, id: number) {
  const list = entityType === 'item' ? listItemAttachments : listLocationAttachments;
  return queryOptions({
    queryKey: [entityType, id, 'files'],
    queryFn: ({ signal }) => allPages((page) => list(id, page, { signal })),
  });
}

export function contentAddress(attachmentId: number): string {
  if (import.meta.env.VITE_DEMO === '1' && attachmentUrlResolver !== null) {
    return attachmentUrlResolver(attachmentId);
  }
  return `/api/v1/attachments/${attachmentId}/content`;
}
