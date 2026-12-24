import { QueryClient } from '@tanstack/react-query';
import { ApiError } from './request';

const MAX_RETRIES = 3;

export function createQueryClient(): QueryClient {
  return new QueryClient({
    defaultOptions: {
      // The server may be on this computer or network, in reach without the internet.
      queries: { networkMode: 'always', retry: shouldRetry },
      mutations: { networkMode: 'always' },
    },
  });
}

/** Whether asking again may help: not when the API refused the request itself. */
export function shouldRetry(failureCount: number, error: Error): boolean {
  const isRefused = error instanceof ApiError && error.status >= 400 && error.status < 500;
  return !isRefused && failureCount < MAX_RETRIES;
}
