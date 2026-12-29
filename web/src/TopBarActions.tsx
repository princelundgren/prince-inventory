import { Button } from '@astryxdesign/core/Button';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { useToast } from '@astryxdesign/core/Toast';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { logOut } from './api/generated/client';
import { hasCode } from './api/request';
import { renewSession } from './api/session';

const SETTINGS = '/settings/fields';

function useSignOut() {
  const queryClient = useQueryClient();
  const showToast = useToast();
  const signOut = useMutation({
    mutationFn: () => logOut(),
    onSuccess: () => renewSession(queryClient),
    onError: (error) => {
      if (!hasCode(error, 'unauthenticated')) {
        showToast({ type: 'error', body: `Not signed out: ${error.message}` });
      }
    },
  });
  return { label: 'Sign out', isPending: signOut.isPending, run: () => signOut.mutate() };
}

function useResetDemo() {
  const queryClient = useQueryClient();
  const showToast = useToast();
  const [isPending, setIsPending] = useState(false);

  async function reset() {
    setIsPending(true);
    try {
      const { resetDemoStore } = await import('./demo/store');
      resetDemoStore();
      queryClient.removeQueries({ type: 'inactive' });
      await queryClient.resetQueries();
      showToast({ body: 'Demo data reset' });
    } finally {
      setIsPending(false);
    }
  }

  return { label: 'Reset demo', isPending, run: () => void reset() };
}

/** The demo has no session to sign out of. */
const useSessionAction = import.meta.env.VITE_DEMO === '1' ? useResetDemo : useSignOut;

/**
 * The end of the top bar: Settings, and signing out. They are buttons, or one menu on a phone,
 * where buttons would cut off the app's name.
 */
export function TopBarActions() {
  const action = useSessionAction();
  const isPhone = useMediaQuery('(max-width: 480px)');

  if (isPhone) {
    return (
      <MoreMenu
        items={[
          { label: 'Settings', href: SETTINGS },
          { label: action.label, onClick: action.run, isDisabled: action.isPending },
        ]}
      />
    );
  }
  return (
    <>
      <Button label="Settings" variant="ghost" href={SETTINGS} />
      <Button
        label={action.label}
        variant="ghost"
        isLoading={action.isPending}
        onClick={action.run}
      />
    </>
  );
}
