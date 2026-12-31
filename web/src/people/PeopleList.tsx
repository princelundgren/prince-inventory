import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { List, ListItem } from '@astryxdesign/core/List';
import { Text } from '@astryxdesign/core/Text';
import { newJoinLink, removePerson } from '../api/generated/client';
import type { PersonSummary } from '../api/generated/model';
import { ConfirmedButton } from './ConfirmedButton';

/**
 * The people, each with what can be done about them: a new link until they have joined, and
 * removal for everyone but `ownId`, the person signed in.
 */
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
          endContent={
            <HStack gap={1}>
              {!person.joined && <NewLinkButton person={person} />}
              {person.id !== ownId && <RemoveButton person={person} />}
            </HStack>
          }
        />
      ))}
    </List>
  );
}

function NewLinkButton({ person: { id, name } }: { person: PersonSummary }) {
  return (
    <ConfirmedButton
      button={{ label: `New link for ${name}`, children: 'New link', size: 'sm', variant: 'ghost' }}
      title={`A new link for ${name}?`}
      subtitle="The old one stops working."
      submitLabel="Make a new link"
      submitVariant="primary"
      send={(confirmation) => newJoinLink(id, confirmation)}
      ifUnconfirmed="If it was made, the old link no longer works. Make a new one again."
    />
  );
}

function RemoveButton({ person: { id, name, joined } }: { person: PersonSummary }) {
  const announce = useAnnounce();
  return (
    <ConfirmedButton
      button={{ label: `Remove ${name}`, children: 'Remove', size: 'sm', variant: 'ghost' }}
      title={`Remove ${name}?`}
      subtitle={
        joined
          ? 'They are signed out, and their password, passkeys, codes and API keys are deleted. Their name stays on their comments.'
          : 'Their join link stops working.'
      }
      submitLabel="Remove"
      submitVariant="destructive"
      send={async (confirmation) => {
        await removePerson(id, confirmation);
        return null;
      }}
      ifUnconfirmed="If the list no longer has them, they were removed."
      onDone={() => announce(`Removed ${name}`)}
    />
  );
}
