import { useClipboard } from '@astryxdesign/core/hooks';
import { useRef, useState } from 'react';

/**
 * Copies `text` for the button beside the field that `field` is put on. When the browser does not
 * copy, as over plain `http`, it selects the field's text and `warning` says to copy it by hand.
 */
export function useCopy(text: string) {
  const field = useRef<HTMLInputElement & HTMLTextAreaElement>(null);
  const [mustCopyByHand, setMustCopyByHand] = useState(false);
  const { copy, isCopied } = useClipboard({ announce: 'Copied' });

  return {
    field,
    label: isCopied ? 'Copied' : 'Copy',
    warning: mustCopyByHand
      ? ({
          type: 'warning',
          message: 'The browser did not copy it. Copy the selected text.',
        } as const)
      : undefined,
    copy: async () => {
      const hasCopied = await copy(text);
      setMustCopyByHand(!hasCopied);
      if (!hasCopied) {
        field.current?.focus();
        field.current?.select();
      }
    },
  };
}
