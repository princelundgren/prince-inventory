import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { hasCode } from '../api/request';
import { writeFailure } from '../api/use-write';
import { useFocusRefused } from '../pages/use-focus-refused';
import { nameProblem, renameMyself } from './own-account';

/** Renames the person signed in. Saving mounts the page anew. */
export function NameForm({ current, isDemo }: { current: string; isDemo: boolean }) {
  const form = useRef<HTMLFormElement>(null);
  const isSending = useRef(false);
  const queryClient = useQueryClient();
  const showToast = useToast();
  const [name, setName] = useState(current);
  const rename = useMutation({
    mutationFn: (name: string) => renameMyself(queryClient, name),
    // The answer remounts the page, so only a toast is still there to say it.
    onSuccess: () => showToast({ body: 'Your name is saved.' }),
    onSettled: () => {
      isSending.current = false;
    },
  });
  const problem = nameProblem(rename.error);
  const failure =
    problem !== undefined || hasCode(rename.error, 'unauthenticated') ? null : rename.error;
  const isChanged = name.trim() !== '' && name.trim() !== current;

  useFocusRefused(form, rename.isPending);

  return (
    <form
      ref={form}
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (!isSending.current && isChanged && !isDemo) {
          isSending.current = true;
          rename.mutate(name);
        }
      }}
    >
      <VStack gap={3} maxWidth={400}>
        {failure !== null && <Banner role="alert" status="error" title={writeFailure(failure)} />}
        <TextInput
          label="Your name"
          description="Shown on your comments."
          autoComplete="username"
          isDisabled={isDemo}
          width="100%"
          value={name}
          onChange={(value) => {
            setName(value);
            if (rename.isError) {
              rename.reset();
            }
          }}
          status={problem === undefined ? undefined : { type: 'error', message: problem }}
        />
        <HStack>
          <Button
            label="Save name"
            type="submit"
            isDisabled={!isChanged || isDemo}
            isLoading={rename.isPending}
          />
        </HStack>
      </VStack>
    </form>
  );
}
