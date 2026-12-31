import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { HStack } from '@astryxdesign/core/HStack';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { isRefused } from '../api/query-client';
import { readAgain, writeFailure } from '../api/use-write';
import { useFocusRefused } from '../pages/use-focus-refused';
import { ConfirmationFields } from './ConfirmationFields';
import { changeOwnPassword, isMismatch, newPasswordProblem } from './own-account';
import { otherFailure } from './refusals';

const EMPTY = { password: '', code: '', newPassword: '', repeated: '' };

/** Changes the password of the person signed in, whose `name` password managers save it under. */
export function PasswordForm({ name }: { name: string }) {
  const form = useRef<HTMLFormElement>(null);
  const submit = useRef<HTMLButtonElement>(null);
  const isSending = useRef(false);
  const queryClient = useQueryClient();
  const showToast = useToast();
  const [fields, setFields] = useState(EMPTY);
  const [hasSubmitted, setHasSubmitted] = useState(false);
  const change = useMutation({
    mutationFn: () => changeOwnPassword(fields.password, fields.newPassword, fields.code),
    onSuccess: () => {
      setFields(EMPTY);
      setHasSubmitted(false);
      showToast({ body: 'Password changed. Your other browsers are signed out.' });
    },
    onSettled: () => {
      isSending.current = false;
      // A recovery code may have been used up.
      void readAgain(queryClient);
    },
    gcTime: 0,
  });
  const newProblem = newPasswordProblem(change.error);
  const failure = newProblem === undefined ? otherFailure(change.error) : null;
  const differs = isMismatch(fields.newPassword, fields.repeated, hasSubmitted);
  const canSubmit = fields.password !== '' && fields.newPassword !== '' && fields.repeated !== '';
  const update = (changed: Partial<typeof EMPTY>) => {
    setFields((fields) => ({ ...fields, ...changed }));
    if (change.isError) {
      change.reset();
    }
  };

  useFocusRefused(form, change.isPending);

  return (
    <form
      ref={form}
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        setHasSubmitted(true);
        if (!isSending.current && canSubmit && fields.newPassword === fields.repeated) {
          isSending.current = true;
          // The fields cannot keep the focus while they are inert.
          submit.current?.focus();
          change.mutate();
        }
      }}
    >
      <input type="text" autoComplete="username" value={name} readOnly hidden />
      <VStack gap={3} maxWidth={400}>
        {failure !== null && (
          <Banner
            role="alert"
            status="error"
            title={writeFailure(failure)}
            description={
              isRefused(failure) ? undefined : 'If the change went through, the new password signs you in.'
            }
          />
        )}
        <FormLayout inert={change.isPending}>
          <ConfirmationFields
            value={fields}
            onChange={({ password, code }) => update({ password, code: code ?? '' })}
            error={change.error}
          />
          <TextInput
            label="New password"
            description="At least 12 characters."
            type="password"
            autoComplete="new-password"
            isRequired
            width="100%"
            value={fields.newPassword}
            onChange={(newPassword) => update({ newPassword })}
            status={newProblem === undefined ? undefined : { type: 'error', message: newProblem }}
          />
          <TextInput
            label="Repeat the new password"
            type="password"
            autoComplete="new-password"
            isRequired
            width="100%"
            value={fields.repeated}
            onChange={(repeated) => update({ repeated })}
            status={differs ? { type: 'error', message: 'The passwords differ.' } : undefined}
          />
        </FormLayout>
        <HStack>
          <Button
            ref={submit}
            label="Change password"
            type="submit"
            isDisabled={!canSubmit}
            isLoading={change.isPending}
          />
        </HStack>
      </VStack>
    </form>
  );
}
