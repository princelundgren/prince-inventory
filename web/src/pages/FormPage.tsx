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
import { PageCard, PageColumn } from './PageColumn';
import { PageTitle } from './PageTitle';
import { useFocusIfLost } from './use-focus-if-lost';
import { showDescriptions } from './use-focus-refused';
import { useIsMounted } from './use-is-mounted';

/** A form that was sent, where there is more to say than which page to open. */
export interface Saved {
  address: string;
  /** The history state of that page. */
  state?: unknown;
  /** What was not done, said in a message when the form's page was left before it was saved. */
  problem?: string;
}

interface FormPageProps {
  title: string;
  /** Whether leaving the page would lose something. */
  hasChanges: boolean;
  /** Shows what is wrong with the form, and says whether it can be sent. */
  check: () => boolean;
  /** Sends the form and gives the address of the page to open next. */
  save: () => Promise<string | Saved>;
  cancelHref: string;
  /** The labels of the controls that a value the server refuses can be in, by `Refusal.field`. */
  labels: Record<string, string>;
  /** The controls. `problemOf` gives what the server said about a field, to show on its control. */
  children: (problemOf: (field: string) => string | undefined) => ReactNode;
}

/**
 * A page with a form, which asks before what was typed is lost. Save and Cancel stay at the bottom
 * of the window while the form is longer than it.
 */
export function FormPage(props: FormPageProps) {
  const { title, hasChanges, check, save, cancelHref, labels, children } = props;
  const form = useRef<HTMLFormElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const saveButton = useRef<HTMLButtonElement>(null);
  const banner = useRef<HTMLDivElement>(null);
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
    onSuccess: async (saved) => {
      isSaved.current = true;
      const { address, state, problem } =
        typeof saved === 'string' ? ({ address: saved } as Saved) : saved;
      if (isOnPage.current) {
        await navigate(address, { replace: true, flushSync: true, state });
      } else if (problem !== undefined) {
        showToast({ type: 'error', body: problem });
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
  /** Focuses the first field marked wrong, and says whether there is one. */
  const focusInvalid = () => {
    const field = form.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
    field?.focus();
    showDescriptions(field);
    return Boolean(field);
  };
  useEffect(() => {
    if (saving.error !== null && !focusInvalid()) {
      banner.current?.scrollIntoView({ block: 'nearest' });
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
      focusInvalid();
    }
  };

  return (
    <PageColumn maxWidth={640}>
      <PageTitle page={title} />
      {/* What is focused or scrolled into view stops above the bar with Save and Cancel. */}
      <style>
        {'html { scroll-padding-bottom: calc(var(--size-element-lg) + var(--spacing-8)); }'}
      </style>
      <PageCard>
        <VStack gap={4}>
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
                <Banner ref={banner} role="alert" status="error" title={failure(saving.error)} />
              )}
              <HStack
                gap={2}
                paddingBlock={3}
                style={{
                  position: 'sticky',
                  bottom: 0,
                  // Above the layers that inputs have of their own.
                  zIndex: 1,
                  backgroundColor: 'var(--color-background-surface)',
                  borderTop: 'var(--border-width) solid var(--color-border)',
                }}
              >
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
        </VStack>
      </PageCard>
      <LeaveGuard
        isNeeded={() => hasChanges && !isSaved.current}
        title={saving.isPending ? 'Leave while saving?' : 'Leave without saving?'}
        description={
          saving.isPending
            ? 'If this form cannot be saved, a message says so, but what you changed is lost.'
            : 'What you changed in this form will be lost.'
        }
      />
    </PageColumn>
  );
}
