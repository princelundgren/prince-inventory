import { TextInput } from '@astryxdesign/core/TextInput';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { setUp } from '../api/generated/client';
import { hasCode } from '../api/request';
import { renewSession } from '../api/session';
import { WelcomePage } from './WelcomePage';

export function SetupPage() {
  const [token, setToken] = useState('');
  const [password, setPassword] = useState('');
  const [repeated, setRepeated] = useState('');
  const [hasSubmitted, setHasSubmitted] = useState(false);
  const queryClient = useQueryClient();
  const setup = useMutation({
    mutationFn: () => setUp({ token: token.trim(), password }),
    onSuccess: () => renewSession(queryClient),
  });
  const clearError = () => {
    if (setup.isError) {
      setup.reset();
    }
  };
  const isWrongToken = hasCode(setup.error, 'wrong_setup_token');
  const isStillTyping = !hasSubmitted && password.startsWith(repeated);
  const isMismatch = repeated !== '' && repeated !== password && !isStillTyping;

  return (
    <WelcomePage
      title="Set up PrinceInventory"
      tabTitle="Set up"
      description="Choose the password that signs you in."
      submitLabel="Set password"
      canSubmit={token.trim() !== '' && password !== '' && repeated !== ''}
      isSubmitting={setup.isPending}
      problem={isWrongToken ? null : (setup.error?.message ?? null)}
      onSubmit={() => {
        setHasSubmitted(true);
        if (repeated === password) {
          setup.mutate();
        }
      }}
    >
      <TextInput
        label="Setup token"
        description="The server printed it when it started. It is new at each start."
        autoComplete="off"
        hasAutoFocus
        value={token}
        onChange={(value) => {
          setToken(value);
          clearError();
        }}
        status={isWrongToken ? { type: 'error', message: 'The setup token is wrong.' } : undefined}
      />
      <TextInput
        label="Password"
        description="At least 12 characters."
        type="password"
        autoComplete="new-password"
        value={password}
        onChange={(value) => {
          setPassword(value);
          clearError();
        }}
      />
      <TextInput
        label="Repeat the password"
        type="password"
        autoComplete="new-password"
        value={repeated}
        onChange={setRepeated}
        status={isMismatch ? { type: 'error', message: 'The passwords differ.' } : undefined}
      />
    </WelcomePage>
  );
}
