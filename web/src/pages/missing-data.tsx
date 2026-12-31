import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Spinner } from '@astryxdesign/core/Spinner';
import type { UseQueryResult } from '@tanstack/react-query';
import { useRef, type ReactNode } from 'react';
import { PageTitle } from './PageTitle';
import { useFocusIfLost } from './use-focus-if-lost';

interface NotLoadedProps {
  title: string;
  queries: UseQueryResult[];
  /** Stands for the page while it loads, in place of a spinner. */
  skeleton?: ReactNode;
}

/** What a page shows until it has all its data: that it is loading, or what went wrong. */
export function NotLoaded({ title, queries, skeleton }: NotLoadedProps) {
  const failed = queries.filter(({ isError, isFetching }) => isError && !isFetching);
  if (failed.length === 0) {
    return (
      skeleton ?? (
        <Center padding={8}>
          <Spinner size="lg" />
        </Center>
      )
    );
  }
  return (
    <Problem
      title={title}
      description={failed[0]?.error?.message}
      action={
        <Button
          label="Try again"
          onClick={() => failed.forEach((query) => void query.refetch())}
        />
      }
    />
  );
}

export function ItemNotFound() {
  return (
    <Problem
      title="Item not found"
      description="It may have been deleted."
      action={<Button label="All items" href="/" />}
    />
  );
}

export function LocationNotFound() {
  return (
    <Problem
      title="Location not found"
      description="It may have been deleted."
      action={<Button label="All items" href="/" />}
    />
  );
}

export function FieldNotFound() {
  return (
    <Problem
      title="Field not found"
      description="It may have been deleted."
      action={<Button label="Custom fields" href="/settings/fields" />}
    />
  );
}

export function FieldNotEditable() {
  return (
    <Problem
      title="This field cannot be edited here"
      description="The browser cannot hold its definition exactly. Change it with pinv or the API."
      action={<Button label="Custom fields" href="/settings/fields" />}
    />
  );
}

interface ProblemProps {
  title: string;
  description: string | undefined;
  action: ReactNode;
}

/** Says what is wrong in place of a page, and takes the focus if what had it is gone. */
export function Problem({ title, description, action }: ProblemProps) {
  const problem = useRef<HTMLDivElement>(null);
  useFocusIfLost(problem);

  return (
    <>
      <PageTitle page={title} />
      <EmptyState
        ref={problem}
        tabIndex={-1}
        style={{ outline: 'none' }}
        headingLevel={1}
        title={title}
        description={description}
        actions={action}
      />
    </>
  );
}
