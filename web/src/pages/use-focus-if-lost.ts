import { useEffect, useRef, type RefObject } from 'react';

/** Focuses the element, which also scrolls to it, if the control that had the focus went away. */
export function useFocusIfLost(target: RefObject<HTMLElement | null>) {
  useEffect(() => {
    if (document.activeElement === document.body) {
      target.current?.focus();
    }
  }, [target]);
}

/** As `useFocusIfLost`, but for a control in `page` that a render of the caller removes later. */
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
