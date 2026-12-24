import { MutationCache, QueryCache, QueryClient } from '@tanstack/react-query';
import { ApiError, hasCode } from './request';
import { renewSession } from './session';

const MAX_RETRIES = 3;

/** Request Timeout and Too Many Requests: the same request may succeed later. */
const TEMPORARY_REFUSALS = [408, 429];

/** Codes that say the page on screen no longer matches the session. */
const SESSION_CHANGED = ['unauthenticated', 'setup_required', 'already_set_up'];

export function createQueryClient(): QueryClient {
  const onError = (error: Error) => {
    if (SESSION_CHANGED.some((code) => hasCode(error, code))) {
      void renewSession(queryClient);
    }
  };
  const queryClient: QueryClient = new QueryClient({
    defaultOptions: {
      // The server may be on this computer or network, in reach without the internet.
      queries: { networkMode: 'always', retry: shouldRetry },
      mutations: { networkMode: 'always' },
    },
    queryCache: new QueryCache({ onError }),
    mutationCache: new MutationCache({ onError }),
  });
  return queryClient;
}

/** Whether asking again may help: not when the API refused the request itself. */
export function shouldRetry(failureCount: number, error: Error): boolean {
  return !isRefused(error) && failureCount < MAX_RETRIES;
}

/** Whether the API refused the request itself, so that the same one cannot succeed. */
export function isRefused(error: Error): boolean {
  return (
    error instanceof ApiError &&
    error.status >= 400 &&
    error.status < 500 &&
    !TEMPORARY_REFUSALS.includes(error.status)
  );
}
