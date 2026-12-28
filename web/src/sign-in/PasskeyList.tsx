import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { List, ListItem } from '@astryxdesign/core/List';
import { Text } from '@astryxdesign/core/Text';
import { Timestamp } from '@astryxdesign/core/Timestamp';
import { useRef, useState } from 'react';
import { removePasskey } from '../api/generated/client';
import type { Passkey } from '../api/generated/model';
import { useWrite } from '../api/use-write';

/** The passkeys, each with the address it works at and a button that removes it. */
export function PasskeyList({ passkeys }: { passkeys: Passkey[] }) {
  return (
    <List hasDividers>
      {passkeys.map((passkey) => (
        <ListItem
          key={passkey.id}
          label={<Text style={{ overflowWrap: 'anywhere' }}>{passkey.name}</Text>}
          description={
            <Text type="supporting" style={{ overflowWrap: 'anywhere' }}>
              For {passkey.host} · added <Timestamp value={passkey.created_at} format="date" />
              {passkey.last_used_at ? (
                <>
                  {' '}
                  · last used <Timestamp value={passkey.last_used_at} format="date" />
                </>
              ) : (
                ' · never used'
              )}
            </Text>
          }
          endContent={<RemoveButton passkey={passkey} />}
        />
      ))}
    </List>
  );
}

function RemoveButton({ passkey: { id, name } }: { passkey: Passkey }) {
  const announce = useAnnounce();
  const isRemoving = useRef(false);
  const [isAsking, setIsAsking] = useState(false);
  const remove = useWrite(
    async () => {
      try {
        await removePasskey(id);
      } finally {
        isRemoving.current = false;
        setIsAsking(false);
      }
    },
    () => announce(`Removed ${name}`),
  );

  return (
    <>
      <Button
        label={`Remove ${name}`}
        size="sm"
        variant="ghost"
        isLoading={remove.isPending}
        onClick={() => setIsAsking(true)}
      >
        Remove
      </Button>
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={() => {
          if (!remove.isPending) {
            setIsAsking(false);
          }
        }}
        title={`Remove the passkey ${name}?`}
        description="It no longer signs in, and all other browsers are signed out. Your device keeps its copy until you delete it there."
        actionLabel="Remove"
        isActionLoading={remove.isPending}
        onAction={() => {
          if (isRemoving.current) {
            return;
          }
          isRemoving.current = true;
          remove.mutate();
        }}
      />
    </>
  );
}
