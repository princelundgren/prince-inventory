import type { MouseEvent } from 'react';
import { afterEach, expect, test, vi } from 'vitest';
import { rowLink } from './row-link';

afterEach(() => {
  vi.unstubAllGlobals();
});

interface Click {
  /** What the click landed on: the link, a cell with a button, or anything else. */
  on?: 'link' | 'controls' | 'cell';
  selected?: string;
  metaKey?: boolean;
  ctrlKey?: boolean;
  defaultPrevented?: boolean;
  onRowClick?: () => void;
  hasLink?: boolean;
}

/** Clicks a row, and says what that opened. There is no DOM here, so the row is a stand-in. */
function click({
  on = 'cell',
  selected = '',
  metaKey = false,
  ctrlKey = false,
  defaultPrevented = false,
  onRowClick,
  hasLink = true,
}: Click) {
  const follow = vi.fn();
  const open = vi.fn();
  vi.stubGlobal('window', { getSelection: () => ({ toString: () => selected }), open });
  // Each stand-in answers only the selector it should be asked for.
  const cell = {
    querySelector: (selector: string) => (selector === 'button' && on === 'controls' ? {} : null),
  };
  const target = {
    closest: (selector: string) => {
      if (selector === 'a') {
        return on === 'link' ? {} : null;
      }
      return selector === 'td' ? cell : null;
    },
  };
  const link = { href: '/items/1', click: follow };
  const row = rowLink.transformBodyRow!(
    { htmlProps: { onClick: onRowClick }, xstyle: [], children: null },
    {} as never,
    0,
  );
  row.htmlProps.onClick?.({
    defaultPrevented,
    metaKey,
    ctrlKey,
    target,
    currentTarget: {
      querySelector: (selector: string) => (selector === 'a' && hasLink ? link : null),
    },
  } as unknown as MouseEvent<HTMLTableRowElement>);
  return { followed: follow.mock.calls.length, opened: open.mock.calls };
}

test('follows the name link from anywhere else on the row', () => {
  expect(click({})).toEqual({ followed: 1, opened: [] });
});

test('opens a new tab for a ⌘-click and a Ctrl-click', () => {
  const newTab = { followed: 0, opened: [['/items/1', '_blank', 'noopener']] };

  expect(click({ metaKey: true })).toEqual(newTab);
  expect(click({ ctrlKey: true })).toEqual(newTab);
});

test("keeps the row's own click handler", () => {
  const onRowClick = vi.fn();

  click({ onRowClick });

  expect(onRowClick).toHaveBeenCalledTimes(1);
});

test('leaves alone a link, a cell with buttons, selected text and a row without a link', () => {
  const nothing = { followed: 0, opened: [] };

  expect(click({ on: 'link' })).toEqual(nothing);
  expect(click({ defaultPrevented: true })).toEqual(nothing);
  expect(click({ on: 'controls' })).toEqual(nothing);
  expect(click({ selected: 'HDMI' })).toEqual(nothing);
  expect(click({ hasLink: false, metaKey: true })).toEqual(nothing);
});
