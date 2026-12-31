import { Banner } from '@astryxdesign/core/Banner';
import { HStack } from '@astryxdesign/core/HStack';
import { Text } from '@astryxdesign/core/Text';
import { useQuery } from '@tanstack/react-query';
import { sessionQuery } from '../api/session';
import { AddPersonButton } from '../people/AddPersonButton';
import { PeopleList } from '../people/PeopleList';
import { peopleQuery } from '../people/people-query';
import { NotLoaded } from './missing-data';
import { RecordPage } from './RecordPage';
import { SettingsTabs } from './SettingsTabs';

export function PeopleSettingsPage() {
  const people = useQuery(peopleQuery);
  const ownId = useQuery(sessionQuery).data?.person?.id;

  if (people.data === undefined) {
    return <NotLoaded title="Could not get the people" queries={[people]} />;
  }
  return (
    <RecordPage title="People">
      <SettingsTabs page="people" />
      {import.meta.env.VITE_DEMO === '1' && (
        <Banner
          status="info"
          title="Demo mode"
          description="Adding people requires a running PrinceInventory server."
        />
      )}
      <Text color="secondary">Everyone here signs in as themselves and has the same access.</Text>
      <HStack>
        <AddPersonButton isDisabled={import.meta.env.VITE_DEMO === '1'} />
      </HStack>
      <PeopleList people={people.data} ownId={ownId} />
    </RecordPage>
  );
}
