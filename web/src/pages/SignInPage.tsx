import { TextInput } from '@astryxdesign/core/TextInput';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { logIn } from '../api/generated/client';
import { hasCode } from '../api/request';
import { renewSession } from '../api/session';
import { WelcomePage } from './WelcomePage';

export function SignInPage() {
  const [password, setPassword] = useState('');
  const queryClient = useQueryClient();
  const signIn = useMutation({
    mutationFn: () => logIn({ password }),
    onSuccess: () => renewSession(queryClient),
  });
  const clearError = () => {
    if (signIn.isError) {
      signIn.reset();
    }
  };
  const isWrongPassword = hasCode(signIn.error, 'wrong_password');

  return (
    <WelcomePage
      title="Prince Inventory"
      description="Sign in to your inventory."
      submitLabel="Sign in"
      canSubmit={password !== ''}
      isSubmitting={signIn.isPending}
      problem={isWrongPassword ? null : (signIn.error?.message ?? null)}
      onSubmit={() => signIn.mutate()}
    >
      <TextInput
        label="Password"
        type="password"
        autoComplete="current-password"
        hasAutoFocus
        value={password}
        onChange={(value) => {
          setPassword(value);
          clearError();
        }}
        status={isWrongPassword ? { type: 'error', message: 'The password is wrong.' } : undefined}
      />
    </WelcomePage>
  );
}
