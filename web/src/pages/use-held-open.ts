import { useEffect, type RefObject } from 'react';

/** Keeps the dialog open while `isHeld`, which Android's "back" would otherwise get past. */
export function useHeldOpen(dialog: RefObject<HTMLDialogElement | null>, isHeld: boolean) {
  // On Android a second "back" closes a dialog whatever its handlers say, unless it has this.
  useEffect(() => {
    if (isHeld) {
      dialog.current?.setAttribute('closedby', 'none');
    } else {
      dialog.current?.removeAttribute('closedby');
    }
  }, [dialog, isHeld]);
}
