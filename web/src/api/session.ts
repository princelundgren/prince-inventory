import { queryOptions, type QueryClient } from '@tanstack/react-query';
import { session } from './generated/client';

const SESSION_KEY = 'session';

/** Never goes stale, so losing the network does not close the page that is open. */
export const sessionQuery = queryOptions({
  queryKey: [SESSION_KEY],
  queryFn: ({ signal }) => session({ signal }),
  staleTime: Number.POSITIVE_INFINITY,
});

/** Drops all data at once, then asks the server who is signed in. */
export async function renewSession(queryClient: QueryClient): Promise<void> {
  queryClient.removeQueries({ predicate: ({ queryKey }) => queryKey[0] !== SESSION_KEY });
  await queryClient.resetQueries({ queryKey: sessionQuery.queryKey });
}
