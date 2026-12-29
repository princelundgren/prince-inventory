import { QueryClient } from '@tanstack/react-query';
import { afterEach, describe, expect, test, vi } from 'vitest';
import {
  canSubmitComment,
  commentExcerpt,
  commentTargetKey,
  isCommentEdited,
  MAX_COMMENT_LEN,
  shownCommentLimit,
} from './comment-state';
import { commentsQuery } from './comments-query';

afterEach(() => vi.unstubAllGlobals());

describe('comment state helpers', () => {
  test('commentTargetKey uniquely keys item and location targets', () => {
    expect(commentTargetKey('item', 7)).toBe('item:7');
    expect(commentTargetKey('location', 7)).toBe('location:7');
    expect(commentTargetKey('item', 7)).not.toBe(commentTargetKey('item', 8));
  });

  test('isCommentEdited reports whether updated_at differs from created_at', () => {
    expect(
      isCommentEdited({
        created_at: '2026-01-01T10:00:00.000Z',
        updated_at: '2026-01-01T10:00:00.000Z',
      }),
    ).toBe(false);
    expect(
      isCommentEdited({
        created_at: '2026-01-01T10:00:00.000Z',
        updated_at: '2026-01-01T10:05:00.000Z',
      }),
    ).toBe(true);
  });

  test('canSubmitComment rejects blank or oversized bodies and accepts valid text', () => {
    expect(canSubmitComment('')).toBe(false);
    expect(canSubmitComment('   \n\t  ')).toBe(false);
    expect(canSubmitComment('Replaced chuck')).toBe(true);
    expect(canSubmitComment(`  ${'a'.repeat(MAX_COMMENT_LEN)}  `)).toBe(true);
    expect(canSubmitComment('a'.repeat(MAX_COMMENT_LEN + 1))).toBe(false);
  });

  test('shownCommentLimit gives the limit only when the text is near it', () => {
    const threshold = Math.floor(MAX_COMMENT_LEN * 0.8);
    expect(shownCommentLimit('a'.repeat(threshold))).toBeUndefined();
    expect(shownCommentLimit('a'.repeat(threshold + 1))).toBe(MAX_COMMENT_LEN);
  });

  test('commentExcerpt keeps short single-line text and trims long or multi-line bodies', () => {
    expect(commentExcerpt('Replaced chuck')).toBe('Replaced chuck');
    expect(commentExcerpt('Line one\nLine two')).toBe('Line one…');
    expect(commentExcerpt('a'.repeat(45))).toBe(`${'a'.repeat(40)}…`);
  });
});

describe('commentsQuery', () => {
  test('fetches every page of item comments with item query key', async () => {
    const requests: string[] = [];
    vi.stubGlobal('fetch', (url: string) => {
      requests.push(url);
      return Promise.resolve(Response.json({ items: [{ id: requests.length }], total: 2 }));
    });
    const query = commentsQuery('item', 12);
    expect(query.queryKey).toEqual(['item', 12, 'comments']);
    const items = await new QueryClient().fetchQuery(query);
    expect(items).toHaveLength(2);
    expect(requests).toEqual([
      '/api/v1/items/12/comments?limit=200&offset=0',
      '/api/v1/items/12/comments?limit=200&offset=1',
    ]);
  });

  test('fetches location comments from the locations endpoint', async () => {
    const requests: string[] = [];
    vi.stubGlobal('fetch', (url: string) => {
      requests.push(url);
      return Promise.resolve(Response.json({ items: [], total: 0 }));
    });
    const query = commentsQuery('location', 4);
    expect(query.queryKey).toEqual(['location', 4, 'comments']);
    await new QueryClient().fetchQuery(query);
    expect(requests).toEqual(['/api/v1/locations/4/comments?limit=200&offset=0']);
  });
});
