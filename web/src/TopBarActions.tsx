import { Avatar } from '@astryxdesign/core/Avatar';
import { DropdownMenu } from '@astryxdesign/core/DropdownMenu';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { useToast } from '@astryxdesign/core/Toast';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { accountMenuItems } from './account-menu';
import { logOut } from './api/generated/client';
import { hasCode } from './api/request';
import { renewSession, sessionQuery } from './api/session';

/**
 * The end of the top bar: the signed-in person's menu, with their account, Settings and signing
 * out. Renders nothing until the session names a person, and no signing out in the demo.
 */
export function TopBarActions() {
  const queryClient = useQueryClient();
  const showToast = useToast();
  // Below Astryx's `md` breakpoint the name does not fit beside the app's.
  const isNarrow = useMediaQuery('(max-width: 767px)');
  const name = useQuery(sessionQuery).data?.person?.name;
  const signOut = useMutation({
    mutationFn: () => logOut(),
    onSuccess: () => renewSession(queryClient),
    onError: (error) => {
      if (!hasCode(error, 'unauthenticated')) {
        showToast({ type: 'error', body: `Not signed out: ${error.message}` });
      }
    },
  });

  if (name === undefined) {
    return null;
  }
  return (
    <DropdownMenu
      button={{
        label: name,
        // Hidden from screen readers: the button is named for the person already.
        icon: <Avatar name={name} size="sm" tooltip={false} aria-hidden />,
        isIconOnly: isNarrow,
        variant: 'ghost',
        isLoading: signOut.isPending,
      }}
      alignment="end"
      items={accountMenuItems({
        name,
        isDemo: import.meta.env.VITE_DEMO === '1',
        onSignOut: () => signOut.mutate(),
      })}
    />
  );
}
