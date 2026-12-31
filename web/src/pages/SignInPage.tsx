import { Button } from '@astryxdesign/core/Button';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { finishSignIn, logIn, startSignIn } from '../api/generated/client';
import { hasCode } from '../api/request';
import { renewSession, sessionQuery } from '../api/session';
import { passkeyObstacle, signInProblem, signWithPasskey } from '../sign-in/passkeys';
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
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');
  const [code, setCode] = useState('');
  const queryClient = useQueryClient();
  const isStartingPasskey = useRef(false);
  const isStartingSignIn = useRef(false);
  const session = useQuery(sessionQuery);
  const asksName = session.data?.name_needed === true;
  const offersPasskey = session.data?.passkeys === true && passkeyObstacle(window) === undefined;
  const passkey = useMutation({
    mutationFn: async () => {
      const { id, options } = await startSignIn();
      await finishSignIn({ id, credential: await signWithPasskey(options) });
    },
    onSuccess: () => renewSession(queryClient),
    onError: (error) => {
      if (hasCode(error, 'passkeys_unavailable')) {
        void queryClient.invalidateQueries({ queryKey: sessionQuery.queryKey });
      }
    },
    onSettled: () => {
      isStartingPasskey.current = false;
    },
  });
  const signIn = useMutation({
    mutationFn: () => {
      const login = asksName ? { name, password } : { password };
      return logIn(step === 'code' ? { ...login, code } : login);
    },
    onSuccess: () => renewSession(queryClient),
    onError: (error) => {
      setStep(stepAfter(error, step));
      // A second person may have joined since the page asked, and now a name is needed.
      if (hasCode(error, 'wrong_password')) {
        void queryClient.invalidateQueries({ queryKey: sessionQuery.queryKey });
      }
    },
    onSettled: () => {
      isStartingSignIn.current = false;
    },
  });
  const clearError = () => {
    if (signIn.isError) {
      signIn.reset();
    }
    if (passkey.isError) {
      passkey.reset();
    }
  };
  const refusedPassword = passwordProblem(signIn.error);
  // The server does not say which of the two is wrong.
  const wrongPassword =
    refusedPassword !== undefined && asksName
      ? 'The name or password is wrong.'
      : refusedPassword;
  const wrongCode = codeProblem(signIn.error, 'sign-in', offersPasskey);
  // That a code is needed, the step itself says.
  const isShown =
    wrongPassword !== undefined ||
    wrongCode !== undefined ||
    hasCode(signIn.error, 'code_required');

  return (
    <WelcomePage
      title="PrinceInventory"
      tabTitle="Sign in"
      description={step === 'code' ? 'Enter your code to sign in.' : 'Sign in to your inventory.'}
      submitLabel="Sign in"
      canSubmit={
        !passkey.isPending &&
        (step === 'code'
          ? !isBlankCode(code)
          : password !== '' && (!asksName || name.trim() !== ''))
      }
      isSubmitting={signIn.isPending}
      problem={signInProblem(passkey.error) ?? (isShown ? null : (signIn.error?.message ?? null))}
      onSubmit={() => {
        if (isStartingPasskey.current || isStartingSignIn.current) {
          return;
        }
        isStartingSignIn.current = true;
        passkey.reset();
        signIn.mutate();
      }}
      alternative={
        offersPasskey && (
          <Button
            label="Sign in with a passkey"
            variant="primary"
            width="100%"
            isDisabled={signIn.isPending}
            isLoading={passkey.isPending}
            onClick={() => {
              if (isStartingPasskey.current || isStartingSignIn.current || signIn.isPending) {
                return;
              }
              isStartingPasskey.current = true;
              signIn.reset();
              passkey.mutate();
            }}
          />
        )
      }
    >
      {step === 'password' && asksName && (
        <TextInput
          key="name"
          label="Name"
          autoComplete="username"
          autoCapitalize="off"
          hasAutoCorrect={false}
          hasSpellCheck={false}
          hasAutoFocus
          value={name}
          onChange={(value) => {
            setName(value);
            clearError();
          }}
        />
      )}
      {step === 'password' ? (
        <TextInput
          key="password"
          label="Password"
          type="password"
          autoComplete="current-password"
          hasAutoFocus={!asksName}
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
