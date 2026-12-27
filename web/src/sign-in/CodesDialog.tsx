import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { HStack } from '@astryxdesign/core/HStack';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { Text } from '@astryxdesign/core/Text';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useId, useRef, useState, type ReactNode } from 'react';
import {
  replaceRecoveryCodes,
  startCodes,
  turnCodesOff,
  turnCodesOn,
} from '../api/generated/client';
import type { CodeSecret, Confirmation } from '../api/generated/model';
import { isRefused } from '../api/query-client';
import { hasCode } from '../api/request';
import { readAgain, writeFailure } from '../api/use-write';
import { qrPath } from '../items/label';
import { LeaveGuard } from '../pages/LeaveGuard';
import { useCopy } from '../pages/use-copy';
import { useFocusRefused } from '../pages/use-focus-refused';
import { useHeldOpen } from '../pages/use-held-open';
import { ConfirmationFields } from './ConfirmationFields';
import { isBlankCode, otherFailure } from './refusals';

/** Turning codes on, replacing the recovery codes, or turning codes off. */
export type CodesChange = 'on' | 'recovery' | 'off';

const CHANGES = {
  on: {
    title: 'Turn codes on',
    subtitle: 'First, your password.',
    submit: 'Continue',
    ifUnconfirmed: undefined,
  },
  recovery: {
    title: 'New recovery codes',
    subtitle: 'The old ones stop working.',
    submit: 'Make new codes',
    ifUnconfirmed: 'If it was made, the old codes no longer work. Make new ones again.',
  },
  off: {
    title: 'Turn codes off',
    subtitle: 'The password alone will sign in, and the recovery codes stop working.',
    submit: 'Turn codes off',
    ifUnconfirmed: undefined,
  },
};

interface Made {
  recoveryCodes: string[];
  /** The passkeys and keys that still work, which turning codes on names. */
  passkeys: string[];
  apiKeys: string[];
}

type Confirmed = { secret: CodeSecret } | { made: Made } | 'off';

async function confirm(change: CodesChange, confirmation: Confirmation): Promise<Confirmed> {
  switch (change) {
    case 'on':
      return { secret: await startCodes(confirmation) };
    case 'recovery': {
      const { recovery_codes } = await replaceRecoveryCodes(confirmation);
      return { made: { recoveryCodes: recovery_codes, passkeys: [], apiKeys: [] } };
    }
    case 'off':
      await turnCodesOff(confirmation);
      return 'off';
  }
}

interface CodesDialogProps {
  /** The change to make, or `null` while the dialog is closed. */
  change: CodesChange | null;
  onClose: () => void;
  onTurnedOff: () => void;
}

/**
 * Makes a change to the codes. It must stay mounted while the page reads what the change did, since
 * it alone holds the recovery codes.
 */
export function CodesDialog({ change, onClose, onTurnedOff }: CodesDialogProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const isSending = useRef(false);
  const queryClient = useQueryClient();
  const onSettled = () => {
    isSending.current = false;
    void readAgain(queryClient);
  };
  const first = useMutation({
    mutationFn: ([change, confirmation]: [CodesChange, Confirmation]) =>
      confirm(change, confirmation),
    onSuccess: (confirmed) => {
      if (confirmed === 'off') {
        onTurnedOff();
        close(true);
      }
    },
    onSettled,
    // The answers hold secrets, which are not kept once the dialog is closed.
    gcTime: 0,
  });
  // Turning codes on ends the session. After a lost answer, reading at once would swap the warning
  // for the sign-in page, so that waits until the dialog is closed.
  const turnOn = useMutation({
    mutationFn: async (code: string): Promise<Made> => {
      const { recovery_codes, passkeys, api_keys } = await turnCodesOn({ code });
      return { recoveryCodes: recovery_codes, passkeys, apiKeys: api_keys };
    },
    onSettled: (_made, error) => {
      isSending.current = false;
      if (error === null || isRefused(error)) {
        void readAgain(queryClient);
      }
    },
    gcTime: 0,
  });
  const secret =
    typeof first.data === 'object' && 'secret' in first.data ? first.data.secret : null;
  const made =
    turnOn.data ??
    (typeof first.data === 'object' && 'made' in first.data ? first.data.made : null);
  const isPending = first.isPending || turnOn.isPending;
  const mustStayOpen = isPending || made !== null;
  useHeldOpen(dialog, mustStayOpen);

  function close(isDone = false) {
    if (isDone || (!isPending && !isSending.current)) {
      onClose();
      first.reset();
      turnOn.reset();
      void readAgain(queryClient);
    }
  }
  const once = (send: () => void) => {
    if (!isSending.current) {
      isSending.current = true;
      send();
    }
  };
  // Without a waiting secret there is nothing to send a code for.
  const isSecretGone = hasCode(turnOn.error, 'codes_not_started');
  const startAgain = () => {
    first.reset();
    turnOn.reset();
  };

  let content: ReactNode = null;
  if (made !== null) {
    content = <RecoveryCodes made={made} onClose={() => close()} />;
  } else if (secret !== null && !isSecretGone) {
    content = (
      <FirstCodeForm
        secret={secret}
        isSending={turnOn.isPending}
        error={turnOn.error}
        clearError={() => {
          if (turnOn.isError) {
            turnOn.reset();
          }
        }}
        onSend={(code) => once(() => turnOn.mutate(code))}
        onCancel={() => close()}
      />
    );
  } else if (change !== null) {
    content = (
      <ConfirmForm
        key={change}
        change={change}
        isSending={first.isPending}
        error={isSecretGone ? turnOn.error : first.error}
        clearError={() => {
          if (isSecretGone) {
            startAgain();
          } else if (first.isError) {
            first.reset();
          }
        }}
        onSend={(confirmation) =>
          once(() => {
            turnOn.reset();
            first.mutate([change, confirmation]);
          })
        }
        onCancel={() => close()}
      />
    );
  }

  return (
    <>
      <Dialog
        ref={dialog}
        isOpen={change !== null}
        onOpenChange={() => close()}
        purpose={made !== null ? 'required' : 'form'}
        width={480}
      >
        {content}
      </Dialog>
      {change !== null && (
        <LeaveGuard
          isNeeded={() => isSending.current || mustStayOpen}
          title={made !== null ? 'Leave without the recovery codes?' : 'Leave before the answer?'}
          description={
            made !== null
              ? 'They are not shown again. If you have not saved them, make new ones.'
              : 'You will not see what the server answers.'
          }
        />
      )}
    </>
  );
}

interface StepFormProps {
  title: string;
  subtitle: string;
  submitLabel: string;
  isSending: boolean;
  /** Whether everything the step sends is filled in. */
  canSubmit: boolean;
  error: Error | null;
  /** What to do if the server did not confirm the change. */
  ifUnconfirmed?: string;
  onSubmit: () => void;
  onCancel: () => void;
  children: ReactNode;
}

function StepForm(props: StepFormProps) {
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const submit = useRef<HTMLButtonElement>(null);
  const failure = otherFailure(props.error);
  useFocusRefused(form, props.isSending);

  return (
    <Layout
      header={<DialogHeader title={props.title} subtitle={props.subtitle} />}
      content={
        <LayoutContent>
          <form
            ref={form}
            id={id}
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              // The fields cannot keep the focus while they are inert.
              submit.current?.focus();
              props.onSubmit();
            }}
          >
            <VStack gap={4}>
              {failure !== null && (
                <Banner
                  role="alert"
                  status="error"
                  title={
                    hasCode(failure, 'codes_not_started')
                      ? 'The server no longer has this secret. Start again.'
                      : writeFailure(failure)
                  }
                  description={isRefused(failure) ? undefined : props.ifUnconfirmed}
                />
              )}
              <FormLayout inert={props.isSending}>{props.children}</FormLayout>
            </VStack>
          </form>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button
              label="Cancel"
              variant="ghost"
              isDisabled={props.isSending}
              onClick={props.onCancel}
            />
            <Button
              ref={submit}
              label={props.submitLabel}
              type="submit"
              form={id}
              variant="primary"
              isDisabled={!props.canSubmit}
              isLoading={props.isSending}
            />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}

interface ConfirmFormProps {
  change: CodesChange;
  isSending: boolean;
  error: Error | null;
  clearError: () => void;
  onSend: (confirmation: Confirmation) => void;
  onCancel: () => void;
}

function ConfirmForm({ change, isSending, error, clearError, onSend, onCancel }: ConfirmFormProps) {
  const [confirmation, setConfirmation] = useState<Confirmation>({ password: '' });
  const { title, subtitle, submit, ifUnconfirmed } = CHANGES[change];

  return (
    <StepForm
      title={title}
      subtitle={subtitle}
      submitLabel={submit}
      isSending={isSending}
      canSubmit={confirmation.password !== ''}
      error={error}
      ifUnconfirmed={ifUnconfirmed}
      onSubmit={() => onSend(confirmation)}
      onCancel={onCancel}
    >
      <ConfirmationFields
        hasAutoFocus
        value={confirmation}
        onChange={(value) => {
          setConfirmation(value);
          clearError();
        }}
        error={error}
      />
    </StepForm>
  );
}

interface FirstCodeFormProps {
  secret: CodeSecret;
  isSending: boolean;
  error: Error | null;
  clearError: () => void;
  onSend: (code: string) => void;
  onCancel: () => void;
}

function FirstCodeForm({
  secret,
  isSending,
  error,
  clearError,
  onSend,
  onCancel,
}: FirstCodeFormProps) {
  const [code, setCode] = useState('');
  const { field, label, warning, copy } = useCopy(secret.secret);
  const { size, path } = qrPath(secret.url);

  return (
    <StepForm
      title="Turn codes on"
      subtitle="Scan the QR code with an authenticator app, then enter the code it shows."
      submitLabel="Turn codes on"
      isSending={isSending}
      canSubmit={!isBlankCode(code)}
      error={hasCode(error, 'wrong_code') ? null : error}
      ifUnconfirmed="If codes are on now, make new recovery codes, since these were not shown."
      onSubmit={() => onSend(code)}
      onCancel={onCancel}
    >
      <HStack hAlign="center">
        {/* Black on white in both themes, which is what cameras read best. */}
        <svg
          viewBox={`0 0 ${size} ${size}`}
          width={200}
          height={200}
          role="img"
          aria-label="QR code of the secret"
        >
          <rect width={size} height={size} fill="#fff" />
          <path d={path} fill="#000" />
        </svg>
      </HStack>
      <VStack gap={2}>
        <TextInput
          ref={field}
          label="Secret"
          description="To type into the app, if it cannot scan."
          isReadOnly
          autoComplete="off"
          width="100%"
          value={secret.secret}
          status={warning}
        />
        <HStack>
          <Button label={label} size="sm" onClick={() => void copy()} />
        </HStack>
      </VStack>
      <TextInput
        label="Code from the app"
        autoComplete="one-time-code"
        inputMode="numeric"
        isRequired
        width="100%"
        value={code}
        onChange={(value) => {
          setCode(value);
          clearError();
        }}
        status={
          hasCode(error, 'wrong_code')
            ? {
                type: 'error',
                message:
                  'The code is wrong. Enter the one the app shows now. If it stays wrong, cancel and start again.',
              }
            : undefined
        }
      />
    </StepForm>
  );
}

function RecoveryCodes({
  made: { recoveryCodes, passkeys, apiKeys },
  onClose,
}: {
  made: Made;
  onClose: () => void;
}) {
  const text = recoveryCodes.join('\n');
  const { field, label, warning, copy } = useCopy(text);

  return (
    <Layout
      header={
        <DialogHeader
          title="Your recovery codes"
          subtitle="Save them now. They are not shown again."
        />
      }
      content={
        <LayoutContent>
          <VStack gap={4}>
            <TextArea
              ref={field}
              label="Recovery codes"
              description="Each works once in place of a code, if you lose the app."
              isReadOnly
              hasSpellCheck={false}
              rows={recoveryCodes.length}
              width="100%"
              value={text}
              onChange={() => undefined}
              status={warning}
            />
            <StillWorking
              warning="These passkeys still sign in without a code. Remove any that you do not know."
              names={passkeys}
            />
            <StillWorking
              warning="These API keys still work without a code. Revoke any that you do not know."
              names={apiKeys}
            />
          </VStack>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button label={label} onClick={() => void copy()} />
            <Button label="I have saved them" variant="primary" onClick={onClose} />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}

function StillWorking({ warning, names }: { warning: string; names: string[] }) {
  if (names.length === 0) {
    return null;
  }
  return (
    <VStack gap={1}>
      <Text>{warning}</Text>
      {names.map((name) => (
        <Text key={name} color="secondary" style={{ overflowWrap: 'anywhere' }}>
          {name}
        </Text>
      ))}
    </VStack>
  );
}
