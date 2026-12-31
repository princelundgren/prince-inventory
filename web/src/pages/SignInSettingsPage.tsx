import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading, Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import type { CodesState, Passkey } from '../api/generated/model';
import { sessionQuery } from '../api/session';
import { AddPasskeyButton } from '../sign-in/AddPasskeyButton';
import { CodesDialog, type CodesChange } from '../sign-in/CodesDialog';
import { codesQuery } from '../sign-in/codes-query';
import { NameForm } from '../sign-in/NameForm';
import { PasskeyList } from '../sign-in/PasskeyList';
import { passkeyObstacle } from '../sign-in/passkeys';
import { passkeysQuery } from '../sign-in/passkeys-query';
import { PasswordForm } from '../sign-in/PasswordForm';
import { NotLoaded } from './missing-data';
import { RecordPage } from './RecordPage';
import { SettingsTabs } from './SettingsTabs';

export function SignInSettingsPage() {
  const codes = useQuery(codesQuery);
  const passkeys = useQuery(passkeysQuery);
  const name = useQuery(sessionQuery).data?.person?.name ?? '';
  const announce = useAnnounce();
  const [change, setChange] = useState<CodesChange | null>(null);

  if (codes.data === undefined || passkeys.data === undefined) {
    return <NotLoaded title="Could not get the sign-in settings" queries={[codes, passkeys]} />;
  }
  return (
    <RecordPage title="Sign-in">
      <SettingsTabs page="sign-in" />
      {import.meta.env.VITE_DEMO === '1' && (
        <Banner
          status="info"
          title="Demo mode"
          description="Your name, password, authenticator codes and passkeys require a running PrinceInventory server."
        />
      )}
      <VStack as="section" gap={3} aria-label="Name">
        <Heading level={2}>Name</Heading>
        <NameForm key={name} current={name} isDemo={import.meta.env.VITE_DEMO === '1'} />
      </VStack>
      <VStack as="section" gap={3} aria-label="Password">
        <Heading level={2}>Password</Heading>
        {import.meta.env.VITE_DEMO === '1' ? (
          <HStack>
            <Button label="Change password" isDisabled />
          </HStack>
        ) : (
          <PasswordForm name={name} />
        )}
      </VStack>
      <VStack as="section" gap={3} aria-label="Codes">
        <Heading level={2}>Codes</Heading>
        <Codes
          state={codes.data}
          hasPasskeys={passkeys.data.length > 0}
          isDemo={import.meta.env.VITE_DEMO === '1'}
          onChange={setChange}
        />
      </VStack>
      <VStack as="section" gap={3} aria-label="Passkeys">
        <Heading level={2}>Passkeys</Heading>
        <Passkeys passkeys={passkeys.data} isDemo={import.meta.env.VITE_DEMO === '1'} />
      </VStack>
      <CodesDialog
        change={change}
        onClose={() => setChange(null)}
        onTurnedOff={() => announce('Codes are off')}
      />
    </RecordPage>
  );
}

interface CodesProps {
  state: CodesState;
  hasPasskeys: boolean;
  isDemo: boolean;
  onChange: (change: CodesChange) => void;
}

function Codes({
  state: { on, recovery_codes_left: left },
  hasPasskeys,
  isDemo,
  onChange,
}: CodesProps) {
  if (!on) {
    return (
      <>
        <Banner
          status="warning"
          title="Codes are off"
          description={
            hasPasskeys
              ? 'The password alone still signs in, although you have a passkey. Turn codes on to also ask for one from an authenticator app.'
              : 'The password alone signs in. Turn codes on to also ask for one from an authenticator app.'
          }
        />
        <HStack>
          <Button
            label="Turn codes on"
            variant="primary"
            isDisabled={isDemo}
            onClick={() => onChange('on')}
          />
        </HStack>
      </>
    );
  }
  return (
    <>
      <Text>
        {hasPasskeys
          ? 'Codes are on. Signing in asks for the password and a code, unless you use a passkey.'
          : 'Codes are on. Signing in asks for the password and a code.'}
      </Text>
      <Text color="secondary">
        {left === 0
          ? 'No recovery codes are left. Make new ones, in case you lose the app.'
          : `${left} recovery ${left === 1 ? 'code is' : 'codes are'} left.`}
      </Text>
      <HStack gap={2} wrap="wrap">
        <Button
          label="New recovery codes"
          isDisabled={isDemo}
          onClick={() => onChange('recovery')}
        />
        <Button
          label="Turn codes off"
          variant="ghost"
          isDisabled={isDemo}
          onClick={() => onChange('off')}
        />
      </HStack>
    </>
  );
}

function Passkeys({ passkeys, isDemo }: { passkeys: Passkey[]; isDemo: boolean }) {
  const obstacle = passkeyObstacle(window);
  return (
    <>
      <Text color="secondary">
        A passkey signs in with your fingerprint, face or PIN, without the password or a code.
      </Text>
      {isDemo ? (
        <HStack>
          <Button label="Add a passkey" isDisabled />
        </HStack>
      ) : obstacle === undefined ? (
        <HStack>
          <AddPasskeyButton />
        </HStack>
      ) : (
        <Banner status="info" title="No passkey can be added here" description={obstacle} />
      )}
      {passkeys.length === 0 ? (
        <Text color="secondary">No passkeys yet</Text>
      ) : (
        <PasskeyList passkeys={passkeys} />
      )}
    </>
  );
}
