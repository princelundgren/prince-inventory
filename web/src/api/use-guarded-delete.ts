import { useState } from 'react';
import { flushSync } from 'react-dom';
import { ApiError } from './request';
import { useWrite } from './use-write';

interface GuardedDelete<Consent> {
  /** The code of the refusal that means consent is needed. */
  needsConsent: string;
  /** Sends the request, the first time without consent. */
  send: (consent: Consent | undefined) => Promise<unknown>;
  onDeleted: () => void | Promise<void>;
}

/**
 * Asks before a delete, and once more, with the server's message, if it is refused until the
 * person agrees to what else it changes.
 */
export function useGuardedDelete<Consent>({
  needsConsent,
  send,
  onDeleted,
}: GuardedDelete<Consent>) {
  const [isAsking, setIsAsking] = useState(false);
  const [refusal, setRefusal] = useState<string>();
  const [isDeleting, setIsDeleting] = useState(false);
  const close = () => {
    setIsAsking(false);
    setRefusal(undefined);
  };
  const remove = useWrite(
    async (consent: Consent | undefined) => {
      setIsDeleting(true);
      try {
        await send(consent);
        return undefined;
      } catch (error) {
        if (consent === undefined && error instanceof ApiError && error.code === needsConsent) {
          return error.message;
        }
        close();
        throw error;
      } finally {
        setIsDeleting(false);
      }
    },
    async (refused) => {
      // The first dialog gives the focus back before the second opens and takes note of it.
      flushSync(close);
      if (refused === undefined) {
        await onDeleted();
      } else {
        setRefusal(refused);
      }
    },
  );

  return {
    isAsking,
    /** Why consent is needed, once the server has said so. */
    refusal,
    isDeleting,
    ask: () => setIsAsking(true),
    cancel: () => {
      if (!isDeleting) {
        close();
      }
    },
    confirm: (consent?: Consent) => remove.mutate(consent),
  };
}
