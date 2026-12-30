import type { TablePlugin } from '@astryxdesign/core/Table';
import type { MouseEvent } from 'react';
import type { PageItemItemsItem } from '../api/generated/model';

function followRowLink(event: MouseEvent<HTMLTableRowElement>) {
  if (event.defaultPrevented) {
    return;
  }
  const target = event.target as Element;
  // A cell with controls keeps its clicks, so that a near miss on one does not leave the list.
  if (target.closest('a') || target.closest('td')?.querySelector('button')) {
    return;
  }
  // Selecting text ends with a click too.
  if (window.getSelection()?.toString()) {
    return;
  }
  const link = event.currentTarget.querySelector('a');
  if (link === null) {
    return;
  }
  if (event.metaKey || event.ctrlKey) {
    window.open(link.href, '_blank', 'noopener');
  } else {
    link.click();
  }
}

/**
 * A click anywhere on a row follows the row's first link. The link stays what the keyboard and
 * screen readers use.
 */
export const rowLink: TablePlugin<PageItemItemsItem> = {
  rowModel: 'flat',
  transformBodyRow: (props) => ({
    ...props,
    htmlProps: {
      ...props.htmlProps,
      onClick: (event) => {
        props.htmlProps.onClick?.(event);
        followRowLink(event);
      },
      style: { ...props.htmlProps.style, cursor: 'pointer' },
    },
  }),
};
