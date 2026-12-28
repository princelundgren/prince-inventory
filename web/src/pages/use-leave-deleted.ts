import { useToast } from '@astryxdesign/core/Toast';
import { useNavigate } from 'react-router';
import { useIsMounted } from './use-is-mounted';

export const DELETED_NAVIGATION_STATE = { leaveDeleted: true } as const;

export function isDeletedNavigation(historyAction: string, state: unknown): boolean {
  return (
    historyAction === 'REPLACE' &&
    typeof state === 'object' &&
    state !== null &&
    'leaveDeleted' in state &&
    (state as { leaveDeleted?: unknown }).leaveDeleted === true
  );
}

/** Leaves the page of a record that was deleted, if it is still open, and says it is gone. */
export function useLeaveDeleted(name: string): () => Promise<void> {
  const isOnPage = useIsMounted();
  const navigate = useNavigate();
  const showToast = useToast();
  return async () => {
    // Before the data is read again, or the page would show that the record is not found.
    if (isOnPage.current) {
      await navigate('/', { replace: true, flushSync: true, state: DELETED_NAVIGATION_STATE });
    }
    showToast({ body: `Deleted ${name}` });
  };
}
