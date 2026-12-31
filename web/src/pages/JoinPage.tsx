import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { useLocation, useNavigate } from 'react-router';
import { join, joinName } from '../api/generated/client';
import { hasCode } from '../api/request';
import { renewSession } from '../api/session';
import { tokenFromHash } from '../people/join-link';
import { isMismatch, newPasswordProblem } from '../sign-in/own-account';
import { NotLoaded, Problem } from './missing-data';
import { WelcomePage } from './WelcomePage';

/**
 * Where a join link leads: its person chooses a password and is signed in. It works signed in or
 * out, so it is to be routed outside `SessionGate`.
 */
export function JoinPage() {
  const token = tokenFromHash(useLocation().hash);
  return token === null ? <DeadLink /> : <Join key={token} token={token} />;
}

function Join({ token }: { token: string }) {
  const name = useQuery({
    queryKey: ['join-name', token],
    queryFn: ({ signal }) => joinName({ token }, { signal }),
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
  });

  if (hasCode(name.error, 'join_link_invalid')) {
    return <DeadLink />;
  }
  if (name.data === undefined) {
    return (
      <Center role="main" minHeight="100dvh" padding={6}>
        <NotLoaded title="Could not check the link" queries={[name]} />
      </Center>
    );
  }
  return <JoinForm token={token} name={name.data.name} />;
}

function DeadLink() {
  return (
    <Center role="main" minHeight="100dvh" padding={6}>
      <Problem
        title="This link no longer works"
        description="A join link works once, for 24 hours. Ask for a new one. If you have chosen your password already, sign in with it."
        action={<Button label="Open PrinceInventory" href="/" />}
      />
    </Center>
  );
}

function JoinForm({ token, name }: { token: string; name: string }) {
  const [password, setPassword] = useState('');
  const [repeated, setRepeated] = useState('');
  const [hasSubmitted, setHasSubmitted] = useState(false);
  const isSending = useRef(false);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const joining = useMutation({
    mutationFn: () => join({ token, password }),
    onSuccess: () => {
      // Not awaited: this page would render again without the data it drops.
      void renewSession(queryClient);
      // Replaced, so that going back does not return to the used link.
      void navigate('/', { replace: true });
    },
    onSettled: () => {
      isSending.current = false;
    },
    gcTime: 0,
  });
  const clearError = () => {
    if (joining.isError) {
      joining.reset();
    }
  };
  const refused = newPasswordProblem(joining.error);
  const differs = isMismatch(password, repeated, hasSubmitted);

  if (hasCode(joining.error, 'join_link_invalid')) {
    return <DeadLink />;
  }
  return (
    <WelcomePage
      title={`Join as ${name}`}
      tabTitle="Join"
      description="Choose the password that signs you in."
      submitLabel="Join"
      canSubmit={password !== '' && repeated !== ''}
      isSubmitting={joining.isPending}
      problem={refused === undefined ? (joining.error?.message ?? null) : null}
      onSubmit={() => {
        setHasSubmitted(true);
        if (!isSending.current && password === repeated) {
          isSending.current = true;
          joining.mutate();
        }
      }}
    >
      <TextInput
        label="Name"
        autoComplete="username"
        isReadOnly
        value={name}
        onChange={() => undefined}
      />
      <TextInput
        label="Password"
        description="At least 12 characters."
        type="password"
        autoComplete="new-password"
        hasAutoFocus
        value={password}
        onChange={(value) => {
          setPassword(value);
          clearError();
        }}
        status={refused === undefined ? undefined : { type: 'error', message: refused }}
      />
      <TextInput
        label="Repeat the password"
        type="password"
        autoComplete="new-password"
        value={repeated}
        onChange={(value) => {
          setRepeated(value);
          clearError();
        }}
        status={differs ? { type: 'error', message: 'The passwords differ.' } : undefined}
      />
    </WelcomePage>
  );
}
