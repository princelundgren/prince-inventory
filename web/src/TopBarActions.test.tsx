import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { expect, test } from 'vitest';
import { SignInState } from './api/generated/model';
import { sessionQuery } from './api/session';
import { TopBarActions } from './TopBarActions';

function topBarEnd(person: { id: number; name: string } | null = { id: 1, name: 'Ann Lee' }): string {
  const queryClient = new QueryClient();
  queryClient.setQueryData(sessionQuery.queryKey, {
    state: person ? SignInState.signed_in : SignInState.signed_out,
    passkeys: false,
    name_needed: false,
    person,
  });
  const router = createMemoryRouter([{ path: '/', element: <TopBarActions /> }]);
  return renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

test('renders nothing until the session names a person', () => {
  expect(topBarEnd(null)).toBe('');
});

test('is one button showing only the avatar, named for the signed-in person, that opens a menu', () => {
  const markup = topBarEnd();

  expect(markup.match(/<button/g)).toHaveLength(1);
  expect(markup).toMatch(/<button[^>]*aria-haspopup="menu"/);
  expect(markup).toMatch(/<button[^>]*aria-label="Ann Lee"/);
  const button = markup.match(/<button[\s\S]*?<\/button>/)?.[0];
  expect(button).toBeDefined();
  expect(button?.replace(/<[^>]+>/g, '')).not.toContain('Ann Lee');
  // The avatar must not add the name to the button's name a second time.
  expect(markup).toMatch(/<[^>]*(?=[^>]*aria-hidden="true")(?=[^>]*aria-label="Ann Lee")[^>]*>/);
});
