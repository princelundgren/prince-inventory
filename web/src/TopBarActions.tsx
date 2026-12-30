import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { useToast } from '@astryxdesign/core/Toast';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { logOut } from './api/generated/client';
import { hasCode } from './api/request';
import { renewSession } from './api/session';
import { GearIcon, SignOutIcon } from './icons';

function SignOutButton() {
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
  return (
    <IconButton
      label="Sign out"
      tooltip="Sign out"
      icon={<Icon icon={SignOutIcon} />}
      variant="ghost"
      isLoading={signOut.isPending}
      onClick={() => signOut.mutate()}
    />
  );
}

/** The end of the top bar: Settings, and signing out. */
export function TopBarActions() {
  return (
    <>
      <IconButton
        label="Settings"
        tooltip="Settings"
        icon={<Icon icon={GearIcon} />}
        variant="ghost"
        href="/settings/fields"
      />
      {/* The demo has no session to sign out of. */}
      {import.meta.env.VITE_DEMO !== '1' && <SignOutButton />}
    </>
  );
}
