import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useRef, type ReactNode } from 'react';
import { flushSync } from 'react-dom';
import { useBeforeUnload, useBlocker, useNavigate } from 'react-router';
import { hasCode } from '../api/request';
import { readAgain, writeFailure } from '../api/use-write';
import { useFocusIfLost } from './use-focus-if-lost';
import { useIsMounted } from './use-is-mounted';

interface FormPageProps {
  title: string;
  /** Whether leaving the page would lose something. */
  hasChanges: boolean;
  /** Shows what is wrong with the form, and says whether it can be sent. */
  check: () => boolean;
  /** Sends the form and gives the address of the page to open next. */
  save: () => Promise<string>;
  cancelHref: string;
  children: ReactNode;
}

/** A page with a form, which asks before what was typed is lost. */
export function FormPage({ title, hasChanges, check, save, cancelHref, children }: FormPageProps) {
  const form = useRef<HTMLFormElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const saveButton = useRef<HTMLButtonElement>(null);
  const isSaved = useRef(false);
  const isOnPage = useIsMounted();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const showToast = useToast();
  const saving = useMutation({
    mutationFn: save,
    onSuccess: async (address) => {
      isSaved.current = true;
      if (isOnPage.current) {
        await navigate(address, { replace: true, flushSync: true });
      }
    },
    onError: (error) => {
      if (!isOnPage.current && !hasCode(error, 'unauthenticated')) {
        showToast({ type: 'error', body: `${title}: ${writeFailure(error)}` });
      }
    },
    // Not awaited, or the message would come only after the data was read.
    onSettled: () => void readAgain(queryClient),
  });
  useFocusIfLost(heading);

  const submit = () => {
    let canSend = false;
    flushSync(() => {
      canSend = check();
    });
    if (canSend) {
      // The fields cannot keep the focus while they are inert.
      saveButton.current?.focus();
      saving.mutate();
    } else {
      form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    }
  };

  return (
    <VStack padding={6} gap={4} maxWidth={640}>
      <Heading level={1} ref={heading} tabIndex={-1} style={{ outline: 'none' }}>
        {title}
      </Heading>
      <form
        ref={form}
        noValidate
        onSubmit={(event) => {
          event.preventDefault();
          if (!saving.isPending) {
            submit();
          }
        }}
      >
        <VStack gap={4}>
          <FormLayout inert={saving.isPending}>{children}</FormLayout>
          {saving.isError && !hasCode(saving.error, 'unauthenticated') && (
            <Banner role="alert" status="error" title={writeFailure(saving.error)} />
          )}
          <HStack gap={2}>
            <Button
              ref={saveButton}
              label="Save"
              type="submit"
              variant="primary"
              isLoading={saving.isPending}
            />
            <Button label="Cancel" href={cancelHref} />
          </HStack>
        </VStack>
      </form>
      <LeaveGuard
        isNeeded={() => hasChanges && !isSaved.current}
        isSaving={saving.isPending}
      />
    </VStack>
  );
}

interface LeaveGuardProps {
  isNeeded: () => boolean;
  isSaving: boolean;
}

function LeaveGuard({ isNeeded, isSaving }: LeaveGuardProps) {
  const blocker = useBlocker(isNeeded);
  useBeforeUnload((event) => {
    if (isNeeded()) {
      event.preventDefault();
    }
  });
  return (
    <AlertDialog
      isOpen={blocker.state === 'blocked'}
      onOpenChange={() => blocker.reset?.()}
      title={isSaving ? 'Leave while saving?' : 'Leave without saving?'}
      description={
        isSaving
          ? 'If this form cannot be saved, a message says so, but what you changed is lost.'
          : 'What you changed in this form will be lost.'
      }
      actionLabel="Leave"
      cancelLabel="Stay"
      onAction={() => blocker.proceed?.()}
    />
  );
}
