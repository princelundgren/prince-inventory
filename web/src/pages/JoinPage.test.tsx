import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { expect, test } from 'vitest';
import { JoinPage } from './JoinPage';

function page(address: string, name?: string): string {
  const queryClient = new QueryClient();
  if (name !== undefined) {
    queryClient.setQueryData(['join-name', 't'], { name });
  }
  const router = createMemoryRouter([{ path: '/join', element: <JoinPage /> }], {
    initialEntries: [address],
  });
  return renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

test('says whom a link is for, with the name for a password manager to save', () => {
  const markup = page('/join#t', 'Ann');

  expect(markup).toContain('Join as Ann');
  expect(markup).toMatch(/<input(?=[^>]*autoComplete="username")(?=[^>]*readOnly)[^>]*value="Ann"/i);
  expect(markup.match(/autoComplete="new-password"/g)).toHaveLength(2);
});

test('asks for no password where the address holds no token', () => {
  const markup = page('/join');

  expect(markup).toContain('This link no longer works');
  expect(markup).not.toContain('<form');
});
