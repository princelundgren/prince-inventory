import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { useEffect } from 'react';
import { useBeforeUnload, useBlocker } from 'react-router';

interface LeaveGuardProps {
  isNeeded: () => boolean;
  title: string;
  description: string;
}

/** Asks before the page is left, also when the browser tab is closed or reloaded. */
export function LeaveGuard({ isNeeded, title, description }: LeaveGuardProps) {
  const blocker = useBlocker(isNeeded);
  useEffect(() => {
    if (blocker.state === 'blocked' && !isNeeded()) {
      blocker.reset();
    }
  }, [blocker, isNeeded]);
  useBeforeUnload((event) => {
    if (isNeeded()) {
      event.preventDefault();
    }
  });
  return (
    <AlertDialog
      isOpen={blocker.state === 'blocked'}
      onOpenChange={() => blocker.reset?.()}
      title={title}
      description={description}
      actionLabel="Leave"
      cancelLabel="Stay"
      onAction={() => blocker.proceed?.()}
    />
  );
}
