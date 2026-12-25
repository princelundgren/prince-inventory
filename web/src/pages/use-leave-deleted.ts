import { useToast } from '@astryxdesign/core/Toast';
import { useNavigate } from 'react-router';
import { useIsMounted } from './use-is-mounted';

/** Leaves the page of a record that was deleted, if it is still open, and says it is gone. */
export function useLeaveDeleted(name: string): () => Promise<void> {
  const isOnPage = useIsMounted();
  const navigate = useNavigate();
  const showToast = useToast();
  return async () => {
    // Before the data is read again, or the page would show that the record is not found.
    if (isOnPage.current) {
      await navigate('/', { replace: true, flushSync: true });
    }
    showToast({ body: `Deleted ${name}` });
  };
}
