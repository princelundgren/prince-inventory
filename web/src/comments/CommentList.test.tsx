import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { expect, test } from 'vitest';
import type { Comment } from '../api/generated/model';
import { CommentList } from './CommentList';

/** The text of a comment's line after its time, for a comment edited since it was added. */
function byline(author: Comment['author']): string {
  const comment: Comment = {
    id: 1,
    entity_type: 'item',
    entity_id: 1,
    body: 'Oiled',
    author,
    created_at: '2030-01-01T00:00:00.000Z',
    updated_at: '2030-01-02T00:00:00.000Z',
  };
  const list = <CommentList entityType="item" id={1} comments={[comment]} />;
  const router = createMemoryRouter([{ path: '/', element: list }]);
  const markup = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  const afterTime = markup.split('</time></span>')[1] ?? '';
  return afterTime.split('</span>')[0].replaceAll('<!-- -->', '');
}

test('names who wrote a comment, says if they are removed, and then that it was edited', () => {
  expect(byline({ id: 2, name: 'Bo', removed: false })).toBe(' by Bo (edited)');
  expect(byline({ id: 2, name: 'Bo', removed: true })).toBe(' by Bo (removed) (edited)');
  expect(byline(null)).toBe(' (edited)');
});
