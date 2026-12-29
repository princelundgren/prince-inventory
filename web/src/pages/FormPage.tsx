import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading } from '@astryxdesign/core/Text';
import { useToast } from '@astryxdesign/core/Toast';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, type ReactNode } from 'react';
import { flushSync } from 'react-dom';
import { useNavigate } from 'react-router';
import { readRefusal } from '../api/refusal';
import { hasCode } from '../api/request';
import { readAgain, writeFailure } from '../api/use-write';
import { LeaveGuard } from './LeaveGuard';
import { PageTitle } from './PageTitle';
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
  /** The labels of the controls that a value the server refuses can be in, by `Refusal.field`. */
  labels: Record<string, string>;
  /** The controls. `problemOf` gives what the server said about a field, to show on its control. */
  children: (problemOf: (field: string) => string | undefined) => ReactNode;
}

/** A page with a form, which asks before what was typed is lost. */
export function FormPage(props: FormPageProps) {
  const { title, hasChanges, check, save, cancelHref, labels, children } = props;
  const form = useRef<HTMLFormElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const saveButton = useRef<HTMLButtonElement>(null);
  const isSaved = useRef(false);
  const isOnPage = useIsMounted();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const showToast = useToast();
  /** The field the server refused, if it is one of this form's. */
  const refusedField = (error: Error) => {
    const refusal = readRefusal(error);
    const label = refusal && labels[refusal.field];
    return refusal && label !== undefined ? { ...refusal, label } : undefined;
  };
  const failure = (error: Error) => {
    const refused = refusedField(error);
    return refused ? `Refused: ${refused.label}: ${refused.problem}` : writeFailure(error);
  };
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
        showToast({ type: 'error', body: `${title}: ${failure(error)}` });
      }
    },
    // Not awaited, or the message would come only after the data was read.
    onSettled: () => void readAgain(queryClient),
  });
  useFocusIfLost(heading);
  useEffect(() => {
    if (saving.error !== null) {
      form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
    }
  }, [saving.error]);
  const refused = saving.error === null ? undefined : refusedField(saving.error);
  const problemOf = (field: string) =>
    refused?.field === field
      ? `${refused.problem.charAt(0).toUpperCase()}${refused.problem.slice(1)}.`
      : undefined;

  const submit = () => {
    let canSend = false;
    flushSync(() => {
      // Or a field the server refused stays marked beside what is wrong now.
      saving.reset();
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
      <PageTitle page={title} />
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
          <FormLayout inert={saving.isPending}>{children(problemOf)}</FormLayout>
          {saving.isError && !hasCode(saving.error, 'unauthenticated') && (
            <Banner role="alert" status="error" title={failure(saving.error)} />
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
        title={saving.isPending ? 'Leave while saving?' : 'Leave without saving?'}
        description={
          saving.isPending
            ? 'If this form cannot be saved, a message says so, but what you changed is lost.'
            : 'What you changed in this form will be lost.'
        }
      />
    </VStack>
  );
}
