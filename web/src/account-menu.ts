import type { DropdownMenuOption } from '@astryxdesign/core/DropdownMenu';

interface AccountMenu {
  name: string;
  isDemo: boolean;
  onSignOut: () => void;
}

/**
 * The rows of the account menu: the person's own under their name, then the household's, which
 * everyone shares. The demo has no "Sign out", since it has no session to end.
 */
export function accountMenuItems({ name, isDemo, onSignOut }: AccountMenu): DropdownMenuOption[] {
  const pages: DropdownMenuOption[] = [
    { type: 'section', title: name, items: [{ label: 'Your account', href: '/account' }] },
    { type: 'divider' },
    { label: 'Household settings', href: '/settings/fields' },
  ];
  return isDemo ? pages : [...pages, { type: 'divider' }, { label: 'Sign out', onClick: onSignOut }];
}
