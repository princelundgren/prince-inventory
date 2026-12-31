import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import { sessionQuery } from '../api/session';
import { peopleQuery } from '../people/people-query';
import { PeopleSettingsPage } from './PeopleSettingsPage';

test('offers a new link only for who has not joined, and removing anyone but yourself', () => {
  const queryClient = new QueryClient();
  queryClient.setQueryData(sessionQuery.queryKey, {
    state: 'signed_in',
    passkeys: false,
    name_needed: true,
    person: { id: 1, name: 'Ann' },
  });
  queryClient.setQueryData(peopleQuery.queryKey, [
    { id: 1, name: 'Ann', joined: true },
    { id: 2, name: 'Bo', joined: true },
    { id: 3, name: 'Cy', joined: false },
  ]);

  const markup = renderToStaticMarkup(
    <QueryClientProvider client={queryClient}>
      <PeopleSettingsPage />
    </QueryClientProvider>,
  );

  const offered = [...markup.matchAll(/aria-label="((?:New link for|Remove) [^"]+)"/g)];
  expect(offered.map((match) => match[1])).toEqual(['Remove Bo', 'New link for Cy', 'Remove Cy']);
});
