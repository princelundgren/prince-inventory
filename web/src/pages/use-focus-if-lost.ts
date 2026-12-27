import { useEffect, useRef, type RefObject } from 'react';

/**
 * Focuses the element on mount, if the control that had the focus went away. It does not scroll,
 * which is the router's to do: to the top of a new page, or back to where one was left.
 */
export function useFocusIfLost(target: RefObject<HTMLElement | null>) {
  useEffect(() => {
    if (document.activeElement === document.body) {
      target.current?.focus({ preventScroll: true });
    }
  }, [target]);
}

/**
 * As `useFocusIfLost`, but for a control in `page` that a render of the caller removes later, and
 * it scrolls to the element.
 */
export function useFocusIfRemoved(
  target: RefObject<HTMLElement | null>,
  page: RefObject<HTMLElement | null>,
) {
  const focused = useRef<EventTarget | null>(null);
  useEffect(() => {
    const container = page.current;
    // Not cleared on `focusout`, which Chrome also sends when the focused element is removed.
    const note = (event: FocusEvent) => {
      focused.current = event.target;
    };
    container?.addEventListener('focusin', note);
    return () => container?.removeEventListener('focusin', note);
  }, [page]);
  useEffect(() => {
    const wasRemoved = focused.current instanceof Element && !focused.current.isConnected;
    if (wasRemoved && document.activeElement === document.body) {
      target.current?.focus();
    }
  });
}
