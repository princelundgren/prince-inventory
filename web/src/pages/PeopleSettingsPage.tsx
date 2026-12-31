import { Text } from '@astryxdesign/core/Text';
import { useQuery } from '@tanstack/react-query';
import { sessionQuery } from '../api/session';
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
      <Text color="secondary">Everyone here signs in as themselves and has the same access.</Text>
      <PeopleList people={people.data} ownId={ownId} />
    </RecordPage>
  );
}
