import { Banner } from '@astryxdesign/core/Banner';
import { Button, type ButtonProps } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { HStack } from '@astryxdesign/core/HStack';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useId, useRef, useState, type ReactNode } from 'react';
import type { Confirmation, JoinLink } from '../api/generated/model';
import { isRefused } from '../api/query-client';
import { readRefusal } from '../api/refusal';
import { readAgain, writeFailure } from '../api/use-write';
import { LeaveGuard } from '../pages/LeaveGuard';
import { useFocusRefused } from '../pages/use-focus-refused';
import { useHeldOpen } from '../pages/use-held-open';
import { ConfirmationFields } from '../sign-in/ConfirmationFields';
import { otherFailure } from '../sign-in/refusals';
import { ShownLink } from './ShownLink';

interface ConfirmedButtonProps {
  /** The button that opens the dialog. */
  button: ButtonProps;
  title: string;
  subtitle?: string;
  submitLabel: string;
  submitVariant: ButtonProps['variant'];
  /** What the change takes besides the password and code, shown above them. */
  fields?: (error: Error | null, clearError: () => void) => ReactNode;
  /** Whether `fields` are filled in. */
  isFilled?: boolean;
  /** Makes the change. A link in the answer is shown before the dialog closes. */
  send: (confirmation: Confirmation) => Promise<JoinLink | null>;
  /** What to do if the server did not confirm the change. */
  ifUnconfirmed: string;
  /** Called when the dialog closes, to empty `fields`. */
  onClose?: () => void;
  /** Called after a change whose answer holds no link. */
  onDone?: () => void;
}

/**
 * A button whose dialog takes the password, and a code while codes are on, before a change to who
 * signs in. It alone holds the link that the answer may give, so it must stay mounted until the
 * dialog is closed.
 */
export function ConfirmedButton(props: ConfirmedButtonProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const isSending = useRef(false);
  const [isOpen, setIsOpen] = useState(false);
  const queryClient = useQueryClient();
  const change = useMutation({
    mutationFn: (confirmation: Confirmation) => props.send(confirmation),
    onSuccess: (link) => {
      if (link === null) {
        close(true);
        props.onDone?.();
      }
    },
    onSettled: () => {
      isSending.current = false;
      // A recovery code may have been used up.
      void readAgain(queryClient);
    },
    // The answer holds the link, which is not kept once the dialog is closed.
    gcTime: 0,
  });
  const link = change.data ?? null;
  const mustStayOpen = change.isPending || link !== null;
  useHeldOpen(dialog, mustStayOpen);

  function close(isDone = false) {
    if (isDone || !change.isPending) {
      setIsOpen(false);
      change.reset();
      props.onClose?.();
    }
  }
  const clearError = () => {
    if (change.isError) {
      change.reset();
    }
  };

  return (
    <>
      <Button {...props.button} onClick={() => setIsOpen(true)} />
      <Dialog
        ref={dialog}
        isOpen={isOpen}
        onOpenChange={() => close()}
        purpose={link !== null ? 'required' : 'form'}
        width={480}
      >
        {link !== null ? (
          <ShownLink link={link} onClose={() => close()} />
        ) : (
          isOpen && (
            <ConfirmForm
              {...props}
              isSending={change.isPending}
              error={change.error}
              clearError={clearError}
              onSend={(confirmation) => {
                if (!isSending.current) {
                  isSending.current = true;
                  change.mutate(confirmation);
                }
              }}
              onCancel={() => close()}
            />
          )
        )}
      </Dialog>
      {/* Mounted while open only: the router takes one blocker, and each row has this button. */}
      {isOpen && (
        <LeaveGuard
          isNeeded={() => isSending.current || mustStayOpen}
          title={link !== null ? 'Leave without the link?' : 'Leave before the answer?'}
          description={
            link !== null
              ? 'It is not shown again. If you have not sent it, make a new one.'
              : 'You will not see what the server answers.'
          }
        />
      )}
    </>
  );
}

interface ConfirmFormProps extends ConfirmedButtonProps {
  isSending: boolean;
  error: Error | null;
  clearError: () => void;
  onSend: (confirmation: Confirmation) => void;
  onCancel: () => void;
}

function ConfirmForm(props: ConfirmFormProps) {
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const submit = useRef<HTMLButtonElement>(null);
  const [confirmation, setConfirmation] = useState({ password: '', code: '' });
  // A refused name is shown by its field.
  const isNameRefused = props.error !== null && readRefusal(props.error)?.field === 'name';
  const failure = isNameRefused ? null : otherFailure(props.error);
  const canSubmit = confirmation.password !== '' && (props.isFilled ?? true);

  useFocusRefused(form, props.isSending);

  return (
    <Layout
      header={<DialogHeader title={props.title} subtitle={props.subtitle} />}
      content={
        <LayoutContent>
          <form
            ref={form}
            id={id}
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              if (canSubmit) {
                // The fields cannot keep the focus while they are inert.
                submit.current?.focus();
                props.onSend(confirmation);
              }
            }}
          >
            <VStack gap={4}>
              {failure !== null && (
                <Banner
                  role="alert"
                  status="error"
                  title={writeFailure(failure)}
                  description={isRefused(failure) ? undefined : props.ifUnconfirmed}
                />
              )}
              <FormLayout inert={props.isSending}>
                {props.fields?.(props.error, props.clearError)}
                <ConfirmationFields
                  hasAutoFocus={props.fields === undefined}
                  value={confirmation}
                  onChange={(value) => {
                    setConfirmation({ password: value.password, code: value.code ?? '' });
                    props.clearError();
                  }}
                  error={props.error}
                />
              </FormLayout>
            </VStack>
          </form>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button
              label="Cancel"
              variant="ghost"
              isDisabled={props.isSending}
              onClick={props.onCancel}
            />
            <Button
              ref={submit}
              label={props.submitLabel}
              type="submit"
              form={id}
              variant={props.submitVariant}
              isDisabled={!canSubmit}
              isLoading={props.isSending}
            />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}
