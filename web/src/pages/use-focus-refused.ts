import { useEffect, type RefObject } from 'react';

/**
 * Puts the focus on the field marked wrong once the answer is in, with its value selected, so that
 * typing replaces it, and with its message in view.
 */
export function useFocusRefused(form: RefObject<HTMLFormElement | null>, isSending: boolean) {
  useEffect(() => {
    if (!isSending) {
      const field = form.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
      field?.focus();
      if (field instanceof HTMLInputElement) {
        field.select();
      }
      // The focus scrolls a dialog only as far as the field, and the message is under it.
      for (const id of field?.getAttribute('aria-describedby')?.split(' ') ?? []) {
        document.getElementById(id)?.scrollIntoView({ block: 'nearest' });
      }
    }
  }, [form, isSending]);
}
