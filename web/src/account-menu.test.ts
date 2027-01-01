import { expect, test, vi } from 'vitest';
import { accountMenuItems } from './account-menu';

const onSignOut = vi.fn();

test('lists Your account and Settings under the name, then Sign out', () => {
  const items = accountMenuItems({ name: 'Ann', isDemo: false, onSignOut });

  expect(items).toEqual([
    {
      type: 'section',
      title: 'Ann',
      items: [
        { label: 'Your account', href: '/account' },
        { label: 'Settings', href: '/settings/fields' },
      ],
    },
    { type: 'divider' },
    { label: 'Sign out', onClick: onSignOut },
  ]);
});

test('offers no Sign out in the demo', () => {
  const items = accountMenuItems({ name: 'Ann', isDemo: true, onSignOut });

  expect(items).toEqual([
    {
      type: 'section',
      title: 'Ann',
      items: [
        { label: 'Your account', href: '/account' },
        { label: 'Settings', href: '/settings/fields' },
      ],
    },
  ]);
});
