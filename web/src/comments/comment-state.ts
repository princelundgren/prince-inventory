import type { Comment, EntityType } from '../api/generated/model';

export const MAX_COMMENT_LEN = 16384;

/** React key of a record's comment section, so switching records resets every unsent draft. */
export function commentTargetKey(entityType: EntityType, id: number): string {
  return `${entityType}:${id}`;
}

/** Whether a comment has been edited since it was created. */
export function isCommentEdited(comment: Pick<Comment, 'created_at' | 'updated_at'>): boolean {
  return comment.updated_at !== comment.created_at;
}

/** Whether a comment body can be submitted (non-blank and within the character limit). */
export function canSubmitComment(body: string): boolean {
  const trimmed = body.trim();
  return trimmed.length > 0 && trimmed.length <= MAX_COMMENT_LEN;
}

/** The limit to show a counter for, or `undefined` while the text is far from it. */
export function shownCommentLimit(body: string): number | undefined {
  return body.length > MAX_COMMENT_LEN * 0.8 ? MAX_COMMENT_LEN : undefined;
}

/** Short single-line excerpt for accessible row button labels and delete confirmations. */
export function commentExcerpt(body: string, maxChars = 40): string {
  const firstLine = body.split('\n', 1)[0] ?? '';
  const chars = [...firstLine];
  if (chars.length > maxChars || body.includes('\n')) {
    return `${chars.slice(0, maxChars).join('')}…`;
  }
  return firstLine;
}
