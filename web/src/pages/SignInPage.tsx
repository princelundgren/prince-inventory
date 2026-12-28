import { TextInput } from '@astryxdesign/core/TextInput';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { logIn } from '../api/generated/client';
import { hasCode } from '../api/request';
import { renewSession } from '../api/session';
import {
  codeProblem,
  isBlankCode,
  passwordProblem,
  stepAfter,
  type SignInStep,
} from '../sign-in/refusals';
import { WelcomePage } from './WelcomePage';

export function SignInPage() {
  const [step, setStep] = useState<SignInStep>('password');
  const [password, setPassword] = useState('');
  const [code, setCode] = useState('');
  const queryClient = useQueryClient();
  const signIn = useMutation({
    mutationFn: () => logIn(step === 'code' ? { password, code } : { password }),
    onSuccess: () => renewSession(queryClient),
    onError: (error) => setStep(stepAfter(error, step)),
  });
  const clearError = () => {
    if (signIn.isError) {
      signIn.reset();
    }
  };
  const wrongPassword = passwordProblem(signIn.error);
  const wrongCode = codeProblem(signIn.error, 'sign-in');
  // That a code is needed, the step itself says.
  const isShown =
    wrongPassword !== undefined ||
    wrongCode !== undefined ||
    hasCode(signIn.error, 'code_required');

  return (
    <WelcomePage
      title="PrinceInventory"
      description={step === 'code' ? 'Enter your code to sign in.' : 'Sign in to your inventory.'}
      submitLabel="Sign in"
      canSubmit={step === 'code' ? !isBlankCode(code) : password !== ''}
      isSubmitting={signIn.isPending}
      problem={isShown ? null : (signIn.error?.message ?? null)}
      onSubmit={() => signIn.mutate()}
    >
      {step === 'password' ? (
        <TextInput
          key="password"
          label="Password"
          type="password"
          autoComplete="current-password"
          hasAutoFocus
          value={password}
          onChange={(value) => {
            setPassword(value);
            clearError();
          }}
          status={
            wrongPassword === undefined ? undefined : { type: 'error', message: wrongPassword }
          }
        />
      ) : (
        <TextInput
          key="code"
          label="Code"
          description="From your authenticator app, or a recovery code."
          autoComplete="one-time-code"
          autoCapitalize="off"
          hasAutoCorrect={false}
          hasSpellCheck={false}
          hasAutoFocus
          value={code}
          onChange={(value) => {
            setCode(value);
            clearError();
          }}
          status={wrongCode === undefined ? undefined : { type: 'error', message: wrongCode }}
        />
      )}
    </WelcomePage>
  );
}
