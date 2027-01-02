import { expect, test, vi } from 'vitest';
import { accountMenuItems } from './account-menu';

const onSignOut = vi.fn();

test('lists Your account under the name, Household settings apart from it, then Sign out', () => {
  const items = accountMenuItems({ name: 'Ann', isDemo: false, onSignOut });

  expect(items).toEqual([
    { type: 'section', title: 'Ann', items: [{ label: 'Your account', href: '/account' }] },
    { type: 'divider' },
    { label: 'Household settings', href: '/settings/fields' },
    { type: 'divider' },
    { label: 'Sign out', onClick: onSignOut },
  ]);
});

test('offers no Sign out in the demo', () => {
  const items = accountMenuItems({ name: 'Ann', isDemo: true, onSignOut });

  expect(items).toEqual([
    { type: 'section', title: 'Ann', items: [{ label: 'Your account', href: '/account' }] },
    { type: 'divider' },
    { label: 'Household settings', href: '/settings/fields' },
  ]);
});
