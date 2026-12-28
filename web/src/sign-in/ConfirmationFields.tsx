import { TextInput } from '@astryxdesign/core/TextInput';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import type { Confirmation } from '../api/generated/model';
import { codesQuery } from './codes-query';
import { codeProblem, needsCode, passwordProblem } from './refusals';

interface ConfirmationFieldsProps {
  value: Confirmation;
  onChange: (value: Confirmation) => void;
  error: Error | null;
  hasAutoFocus?: boolean;
}

/**
 * What a change to how to sign in takes: the password and, while codes are on, a code. To be put
 * in a `FormLayout`.
 */
export function ConfirmationFields({
  value,
  onChange,
  error,
  hasAutoFocus,
}: ConfirmationFieldsProps) {
  const codes = useQuery(codesQuery);
  const [wasAsked, setWasAsked] = useState(false);
  const password = passwordProblem(error);
  const code = codeProblem(error, 'change');
  const isNeeded = needsCode(codes.data?.on, error);
  if (isNeeded && !wasAsked) {
    setWasAsked(true);
  }

  return (
    <>
      <TextInput
        label="Your password"
        description={import.meta.env.VITE_DEMO === '1' ? 'Any password works in demo mode.' : undefined}
        type="password"
        autoComplete="current-password"
        isRequired
        hasAutoFocus={hasAutoFocus}
        width="100%"
        value={value.password}
        onChange={(password) => onChange({ ...value, password })}
        status={password === undefined ? undefined : { type: 'error', message: password }}
      />
      {(isNeeded || wasAsked) && (
        <TextInput
          label="Code"
          description="From your authenticator app, or a recovery code."
          autoComplete="one-time-code"
          autoCapitalize="off"
          hasAutoCorrect={false}
          hasSpellCheck={false}
          isRequired
          width="100%"
          value={value.code ?? ''}
          onChange={(code) => onChange({ ...value, code })}
          status={code === undefined ? undefined : { type: 'error', message: code }}
        />
      )}
    </>
  );
}
