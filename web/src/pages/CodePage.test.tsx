import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { expect, test, vi } from 'vitest';
import { SignInState, type Item } from '../api/generated/model';
import { ApiError } from '../api/request';
import { sessionQuery } from '../api/session';
import { itemCodeQuery } from '../items/item-query';
import { SessionGate } from '../SessionGate';
import { CodePage } from './CodePage';

// A static render runs no effects, so the redirect is shown instead of followed.
vi.mock('react-router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('react-router')>()),
  Navigate: ({ to, replace }: { to: string; replace?: boolean }) => (
    <p>
      redirect to {to} {replace && 'replacing'}
    </p>
  ),
}));

function client(state: SignInState): QueryClient {
  // Without this a static render shows a failed request as one that is starting again.
  const queryClient = new QueryClient({ defaultOptions: { queries: { retryOnMount: false } } });
  queryClient.setQueryData(sessionQuery.queryKey, {
    state,
    passkeys: false,
    name_needed: false,
    person: null,
  });
  return queryClient;
}

function visit(queryClient: QueryClient, address: string): string {
  const router = createMemoryRouter(
    [
      {
        path: '/l/:code',
        element: (
          <SessionGate>
            <CodePage />
          </SessionGate>
        ),
      },
    ],
    { initialEntries: [address] },
  );
  return renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

test('says that no record has an unknown code', async () => {
  const queryClient = client(SignInState.signed_in);
  await queryClient.prefetchQuery({
    ...itemCodeQuery('x'),
    queryFn: () => Promise.reject(new ApiError(404, 'not_found', 'no item has this code')),
    retry: false,
  });

  const markup = visit(queryClient, '/l/x');

  expect(markup).toContain('Not found');
  expect(markup).toContain('No record has this code.');
});

test('asks a signed-out visitor to sign in, and then opens the record at the same address', () => {
  const signedOut = visit(client(SignInState.signed_out), '/l/x');
  const queryClient = client(SignInState.signed_in);
  queryClient.setQueryData(itemCodeQuery('x').queryKey, { id: 7 } as Item);

  const signedIn = visit(queryClient, '/l/x');

  expect(signedOut).toContain('autoComplete="current-password"');
  expect(signedOut).not.toContain('redirect to');
  expect(signedIn).toContain('redirect to /items/7 replacing');
});
