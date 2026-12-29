import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Spinner } from '@astryxdesign/core/Spinner';
import { useQuery } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { SignInState } from './api/generated/model';
import { sessionQuery } from './api/session';
import { PageTitle } from './pages/PageTitle';
import { SetupPage } from './pages/SetupPage';
import { SignInPage } from './pages/SignInPage';

/** Shows the app to a signed-in browser, and to any other the page that gets it signed in. */
export function SessionGate({ children }: { children: ReactNode }) {
  const session = useQuery(sessionQuery);

  if (session.isPending) {
    return (
      <Center role="main" minHeight="100dvh">
        <Spinner size="xl" />
      </Center>
    );
  }
  if (session.isError) {
    return (
      <Center role="main" minHeight="100dvh" padding={6}>
        <PageTitle page="Could not check who is signed in" />
        <EmptyState
          headingLevel={1}
          title="Could not check who is signed in"
          description={session.error.message}
          actions={
            <Button
              label="Try again"
              isLoading={session.isFetching}
              onClick={() => void session.refetch()}
            />
          }
        />
      </Center>
    );
  }
  switch (session.data.state) {
    case SignInState.setup_required:
      return <SetupPage />;
    case SignInState.signed_out:
      return <SignInPage />;
    case SignInState.signed_in:
      return children;
  }
}
