import { useEffect, type RefObject } from 'react';

/** Focuses the element, which also scrolls to it, if the control that had the focus went away. */
export function useFocusIfLost(target: RefObject<HTMLElement | null>) {
  useEffect(() => {
    if (document.activeElement === document.body) {
      target.current?.focus();
    }
  }, [target]);
}
