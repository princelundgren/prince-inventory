import { useToast } from '@astryxdesign/core/Toast';
import { useMutation, useQueryClient, type Query, type QueryClient } from '@tanstack/react-query';
import { isRefused } from './query-client';
import { hasCode } from './request';
import { sessionQuery } from './session';

const isData = ({ queryKey }: Query) => queryKey[0] !== sessionQuery.queryKey[0];

/** Reads all data on screen again, and the rest when it is next shown. The session is kept. */
export function readAgain(queryClient: QueryClient): Promise<void> {
  return queryClient.invalidateQueries({ predicate: isData });
}

/** Whether data on screen could not be read again. One the API refuses, the page shows itself. */
export function isShowingOldData(queryClient: QueryClient): boolean {
  const onScreen = queryClient.getQueryCache().findAll({ type: 'active', predicate: isData });
  return onScreen.some(({ state }) => state.error !== null && !isRefused(state.error));
}

/** Says why a write failed, and whether it may have been done all the same. */
export function writeFailure(error: Error): string {
  return isRefused(error)
    ? `Not changed: ${error.message}`
    : `The server did not confirm the change, so it may have been made: ${error.message}`;
}

/**
 * A write that takes effect at once. It stays pending until the data on screen is read again,
 * and says so when the write failed or that data could not be read.
 */
export function useWrite<Input = void, Answer = unknown>(
  write: (input: Input) => Promise<Answer>,
  onSuccess?: (answer: Answer) => void | Promise<void>,
) {
  const queryClient = useQueryClient();
  const showToast = useToast();
  return useMutation({
    mutationFn: (input: Input) => write(input),
    onSuccess: (answer) => onSuccess?.(answer),
    onError: (error) => {
      if (!hasCode(error, 'unauthenticated')) {
        showToast({ type: 'error', body: writeFailure(error) });
      }
    },
    onSettled: async (_answer, error) => {
      await readAgain(queryClient);
      if (error === null && isShowingOldData(queryClient)) {
        showToast({
          type: 'error',
          body: 'Done, but this page shows old data: it could not be read again.',
        });
      }
    },
  });
}
