import { useEffect, type RefObject } from 'react';

/**
 * Scrolls what describes the field, such as its error message, into view: focusing the field
 * scrolls only as far as the field itself.
 */
export function showDescriptions(field: Element | null | undefined) {
  for (const id of field?.getAttribute('aria-describedby')?.split(' ') ?? []) {
    document.getElementById(id)?.scrollIntoView({ block: 'nearest' });
  }
}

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
      showDescriptions(field);
    }
  }, [form, isSending]);
}
