import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading, Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import type { CodesState } from '../api/generated/model';
import { CodesDialog, type CodesChange } from '../sign-in/CodesDialog';
import { codesQuery } from '../sign-in/codes-query';
import { NotLoaded } from './missing-data';
import { RecordPage } from './RecordPage';
import { SettingsTabs } from './SettingsTabs';

export function SignInSettingsPage() {
  const codes = useQuery(codesQuery);
  const announce = useAnnounce();
  const [change, setChange] = useState<CodesChange | null>(null);

  if (codes.data === undefined) {
    return <NotLoaded title="Could not get the sign-in settings" queries={[codes]} />;
  }
  return (
    <RecordPage title="Sign-in">
      <SettingsTabs page="sign-in" />
      <VStack as="section" gap={3} aria-label="Codes">
        <Heading level={2}>Codes</Heading>
        <Codes state={codes.data} onChange={setChange} />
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
  onChange: (change: CodesChange) => void;
}

function Codes({ state: { on, recovery_codes_left: left }, onChange }: CodesProps) {
  if (!on) {
    return (
      <>
        <Banner
          status="warning"
          title="Codes are off"
          description="The password alone signs in. Turn codes on to also ask for one from an authenticator app."
        />
        <HStack>
          <Button label="Turn codes on" variant="primary" onClick={() => onChange('on')} />
        </HStack>
      </>
    );
  }
  return (
    <>
      <Text>Codes are on. Signing in asks for the password and a code.</Text>
      <Text color="secondary">
        {left === 0
          ? 'No recovery codes are left. Make new ones, in case you lose the app.'
          : `${left} recovery ${left === 1 ? 'code is' : 'codes are'} left.`}
      </Text>
      <HStack gap={2} wrap="wrap">
        <Button label="New recovery codes" onClick={() => onChange('recovery')} />
        <Button label="Turn codes off" variant="ghost" onClick={() => onChange('off')} />
      </HStack>
    </>
  );
}
