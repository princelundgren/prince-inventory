import { List, ListItem } from '@astryxdesign/core/List';
import { Text } from '@astryxdesign/core/Text';
import type { PersonSummary } from '../api/generated/model';

/** The people, saying which of them is signed in, `ownId`, and who has not joined. */
export function PeopleList({ people, ownId }: { people: PersonSummary[]; ownId?: number }) {
  return (
    <List hasDividers>
      {people.map((person) => (
        <ListItem
          key={person.id}
          label={
            <Text style={{ overflowWrap: 'anywhere' }}>
              {person.id === ownId ? `${person.name} (you)` : person.name}
            </Text>
          }
          description={person.joined ? undefined : <Text type="supporting">Has not joined</Text>}
        />
      ))}
    </List>
  );
}
