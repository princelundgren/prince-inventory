import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { sessionQuery } from '../api/session';
import { SignInPage } from './SignInPage';

function fields(nameNeeded: boolean): string[] {
  const queryClient = new QueryClient();
  queryClient.setQueryData(sessionQuery.queryKey, {
    state: 'signed_out',
    passkeys: false,
    name_needed: nameNeeded,
    person: null,
  });
  const markup = renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <SignInPage />
    </QueryClientProvider>,
  );
  return [...markup.matchAll(/autoComplete="([^"]+)"/g)].map((match) => match[1]);
}

test('asks for a name only where the server needs one', () => {
  expect(fields(false)).toEqual(['current-password']);
  expect(fields(true)).toEqual(['username', 'current-password']);
});
