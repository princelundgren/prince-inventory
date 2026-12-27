import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { HStack } from '@astryxdesign/core/HStack';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { RadioList, RadioListItem } from '@astryxdesign/core/RadioList';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useId, useRef, useState } from 'react';
import { createApiKey } from '../api/generated/client';
import type { ApiKeyRequest, NewApiKey, Scope } from '../api/generated/model';
import { isRefused } from '../api/query-client';
import { readAgain, writeFailure } from '../api/use-write';
import { LeaveGuard } from '../pages/LeaveGuard';
import { useCopy } from '../pages/use-copy';
import { useFocusRefused } from '../pages/use-focus-refused';
import { useHeldOpen } from '../pages/use-held-open';
import { ConfirmationFields } from '../sign-in/ConfirmationFields';
import { otherFailure } from '../sign-in/refusals';
import { SCOPES } from './scopes';

/** Creates an API key and shows it, which the server does only once. */
export function NewKeyButton() {
  const dialog = useRef<HTMLDialogElement>(null);
  const isSending = useRef(false);
  const [isOpen, setIsOpen] = useState(false);
  const queryClient = useQueryClient();
  const create = useMutation({
    mutationFn: (request: ApiKeyRequest) => createApiKey(request),
    onSettled: () => {
      isSending.current = false;
      void readAgain(queryClient);
    },
    // The answer holds the key, which is not kept once the dialog is closed.
    gcTime: 0,
  });
  const mustStayOpen = create.isPending || create.isSuccess;
  useHeldOpen(dialog, mustStayOpen);
  const send = (request: ApiKeyRequest) => {
    if (!isSending.current) {
      isSending.current = true;
      create.mutate(request);
    }
  };
  const close = () => {
    if (!create.isPending) {
      setIsOpen(false);
      create.reset();
    }
  };

  return (
    <>
      <Button label="New key" variant="primary" onClick={() => setIsOpen(true)} />
      <Dialog
        ref={dialog}
        isOpen={isOpen}
        onOpenChange={close}
        purpose={create.isSuccess ? 'required' : 'form'}
        width={480}
      >
        {create.isSuccess ? (
          <CreatedKey created={create.data} onClose={close} />
        ) : (
          isOpen && (
            <KeyForm
              isCreating={create.isPending}
              error={create.error}
              clearError={() => {
                if (create.isError) {
                  create.reset();
                }
              }}
              onCreate={send}
              onCancel={close}
            />
          )
        )}
      </Dialog>
      <LeaveGuard
        isNeeded={() => mustStayOpen}
        title={create.isPending ? 'Leave while the key is created?' : 'Leave without the key?'}
        description={
          create.isPending
            ? 'You will not see the key. If the list has it afterwards, revoke it.'
            : 'The key is not shown again. If you have not copied it, revoke it and create another.'
        }
      />
    </>
  );
}

interface KeyFormProps {
  isCreating: boolean;
  error: Error | null;
  clearError: () => void;
  onCreate: (request: ApiKeyRequest) => void;
  onCancel: () => void;
}

function KeyForm({ isCreating, error, clearError, onCreate, onCancel }: KeyFormProps) {
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const createButton = useRef<HTMLButtonElement>(null);
  const [name, setName] = useState('');
  const [scope, setScope] = useState<Scope>('read');
  const [confirmation, setConfirmation] = useState({ password: '', code: '' });
  const failure = otherFailure(error);

  useFocusRefused(form, isCreating);

  return (
    <Layout
      header={<DialogHeader title="New API key" />}
      content={
        <LayoutContent>
          <form
            ref={form}
            id={id}
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              // The fields cannot keep the focus while they are inert.
              createButton.current?.focus();
              onCreate({ name, scope, ...confirmation });
            }}
          >
            <VStack gap={4}>
              <FormLayout inert={isCreating}>
                <TextInput
                  label="Name"
                  isRequired
                  hasAutoFocus
                  description="Such as what will use the key."
                  width="100%"
                  value={name}
                  onChange={setName}
                />
                <RadioList
                  label="What it may do"
                  value={scope}
                  onChange={(scope) => setScope(scope as Scope)}
                >
                  {Object.entries(SCOPES).map(([value, { label, description }]) => (
                    <RadioListItem
                      key={value}
                      value={value}
                      label={label}
                      description={description}
                    />
                  ))}
                </RadioList>
                <ConfirmationFields
                  value={confirmation}
                  onChange={(value) => {
                    setConfirmation({ password: value.password, code: value.code ?? '' });
                    clearError();
                  }}
                  error={error}
                />
              </FormLayout>
              {failure !== null && (
                <Banner
                  role="alert"
                  status="error"
                  title={writeFailure(failure)}
                  description={
                    isRefused(failure)
                      ? undefined
                      : 'If the list has the key, revoke it, since it cannot be shown again.'
                  }
                />
              )}
            </VStack>
          </form>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button label="Cancel" variant="ghost" isDisabled={isCreating} onClick={onCancel} />
            <Button
              ref={createButton}
              label="Create key"
              type="submit"
              form={id}
              variant="primary"
              isDisabled={confirmation.password === ''}
              isLoading={isCreating}
            />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}

interface CreatedKeyProps {
  created: NewApiKey;
  onClose: () => void;
}

function CreatedKey({ created: { key, token }, onClose }: CreatedKeyProps) {
  const { field, label, warning, copy } = useCopy(token);

  return (
    <Layout
      header={
        <DialogHeader
          title={`The key ${key.name}`}
          subtitle="Copy it now. It is not shown again."
        />
      }
      content={
        <LayoutContent>
          <TextInput
            ref={field}
            label="Key"
            isReadOnly
            autoComplete="off"
            width="100%"
            value={token}
            status={warning}
          />
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button label={label} onClick={() => void copy()} />
            <Button label="I have copied it" variant="primary" onClick={onClose} />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}
