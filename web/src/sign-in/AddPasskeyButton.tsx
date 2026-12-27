import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useId, useRef, useState } from 'react';
import { addPasskey, startPasskey } from '../api/generated/client';
import type { PasskeyRequest } from '../api/generated/model';
import { readRefusal } from '../api/refusal';
import { readAgain } from '../api/use-write';
import { LeaveGuard } from '../pages/LeaveGuard';
import { useFocusRefused } from '../pages/use-focus-refused';
import { useHeldOpen } from '../pages/use-held-open';
import { ConfirmationFields } from './ConfirmationFields';
import { addProblem, isDismissed, makePasskey, storeFailure, Unconfirmed } from './passkeys';
import { otherFailure } from './refusals';

/** Adds a passkey: the server is asked, then the device, then the server stores what it made. */
export function AddPasskeyButton() {
  const dialog = useRef<HTMLDialogElement>(null);
  const isAddingRef = useRef(false);
  const [isOpen, setIsOpen] = useState(false);
  const [isAdding, setIsAdding] = useState(false);
  useHeldOpen(dialog, isAdding);
  const handlePending = (pending: boolean) => {
    isAddingRef.current = pending;
    setIsAdding(pending);
  };
  const close = () => {
    if (!isAddingRef.current) {
      setIsOpen(false);
    }
  };

  return (
    <>
      <Button label="Add a passkey" onClick={() => setIsOpen(true)} />
      <Dialog ref={dialog} isOpen={isOpen} onOpenChange={close} purpose="form" width={480}>
        {isOpen && (
          <PasskeyForm
            onPending={handlePending}
            onAdded={() => setIsOpen(false)}
            onCancel={close}
          />
        )}
      </Dialog>
      {isOpen && (
        <LeaveGuard
          isNeeded={() => isAddingRef.current}
          title="Leave before the answer?"
          description="You will not see whether the passkey was added."
        />
      )}
    </>
  );
}

interface PasskeyFormProps {
  onPending: (isPending: boolean) => void;
  onAdded: () => void;
  onCancel: () => void;
}

function PasskeyForm({ onPending, onAdded, onCancel }: PasskeyFormProps) {
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const isSending = useRef(false);
  const announce = useAnnounce();
  const queryClient = useQueryClient();
  const [name, setName] = useState('');
  const [confirmation, setConfirmation] = useState({ password: '', code: '' });
  const [usedCode, setUsedCode] = useState(false);
  const add = useMutation({
    mutationFn: async (request: PasskeyRequest) => {
      const { options } = await startPasskey(request);
      // The server has used up the code by now.
      setUsedCode(request.code !== undefined);
      setConfirmation(({ password }) => ({ password, code: '' }));
      const credential = await makePasskey(options);
      try {
        return await addPasskey({ credential });
      } catch (error) {
        throw storeFailure(error as Error);
      }
    },
    onSuccess: ({ name }) => {
      onAdded();
      announce(`Added ${name}`);
    },
    onSettled: () => {
      isSending.current = false;
      onPending(false);
      void readAgain(queryClient);
    },
    gcTime: 0,
  });
  const nameProblem = add.error === null ? undefined : readRefusal(add.error);
  const isNameRefused = nameProblem?.field === 'name';
  const dismissed = isDismissed(add.error);
  const failure = isNameRefused || dismissed ? null : otherFailure(add.error);
  const clearError = () => {
    if (add.isError) {
      add.reset();
    }
  };

  useFocusRefused(form, add.isPending);

  return (
    <Layout
      header={
        <DialogHeader
          title="Add a passkey"
          subtitle="Your device asks for your fingerprint, face or PIN next."
        />
      }
      content={
        <LayoutContent>
          <form
            ref={form}
            id={id}
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              if (isSending.current || confirmation.password === '') {
                return;
              }
              isSending.current = true;
              setUsedCode(false);
              onPending(true);
              // The fields cannot keep the focus while they are inert.
              addButton.current?.focus();
              const { password, code } = confirmation;
              add.mutate(code === '' ? { name, password } : { name, password, code });
            }}
          >
            <VStack gap={4}>
              {dismissed && (
                <Banner
                  role="status"
                  status="info"
                  title="No passkey was added"
                  description={
                    usedCode
                      ? 'The request was closed or timed out. To try again, enter a new code.'
                      : 'The request was closed or timed out. You can try again.'
                  }
                />
              )}
              {failure !== null && (
                <Banner
                  role="alert"
                  status="error"
                  title={addProblem(failure)}
                  description={
                    usedCode && !(failure instanceof Unconfirmed)
                      ? 'To try again, enter a new code.'
                      : undefined
                  }
                />
              )}
              <FormLayout inert={add.isPending}>
                <TextInput
                  label="Name"
                  isRequired
                  hasAutoFocus
                  autoComplete="off"
                  description="Such as the phone or security key that holds it."
                  width="100%"
                  value={name}
                  onChange={(name) => {
                    setName(name);
                    clearError();
                  }}
                  status={
                    isNameRefused
                      ? { type: 'error', message: `The name ${nameProblem.problem}.` }
                      : undefined
                  }
                />
                <ConfirmationFields
                  value={confirmation}
                  onChange={(value) => {
                    setConfirmation({ password: value.password, code: value.code ?? '' });
                    clearError();
                  }}
                  error={add.error}
                />
              </FormLayout>
            </VStack>
          </form>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button label="Cancel" variant="ghost" isDisabled={add.isPending} onClick={onCancel} />
            <Button
              ref={addButton}
              label="Add passkey"
              type="submit"
              form={id}
              variant="primary"
              isDisabled={confirmation.password === ''}
              isLoading={add.isPending}
            />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}
