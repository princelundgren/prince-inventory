import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { List, ListItem } from '@astryxdesign/core/List';
import { Text } from '@astryxdesign/core/Text';
import { Timestamp } from '@astryxdesign/core/Timestamp';
import { useState } from 'react';
import { revokeApiKey } from '../api/generated/client';
import type { ApiKey } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { SCOPES } from './scopes';

export function KeyList({ keys }: { keys: ApiKey[] }) {
  return (
    <List hasDividers>
      {keys.map((key) => (
        <ListItem
          key={key.id}
          label={<Text style={{ overflowWrap: 'anywhere' }}>{key.name}</Text>}
          description={
            <Text type="supporting">
              {SCOPES[key.scope].label} · created <Timestamp value={key.created_at} format="date" />
            </Text>
          }
          endContent={<RevokeButton apiKey={key} />}
        />
      ))}
    </List>
  );
}

function RevokeButton({ apiKey: { id, name } }: { apiKey: ApiKey }) {
  const announce = useAnnounce();
  const [isAsking, setIsAsking] = useState(false);
  const revoke = useWrite(
    async () => {
      try {
        await revokeApiKey(id);
      } finally {
        setIsAsking(false);
      }
    },
    () => announce(`Revoked ${name}`),
  );

  return (
    <>
      <Button
        label={`Revoke ${name}`}
        size="sm"
        variant="ghost"
        isLoading={revoke.isPending}
        onClick={() => setIsAsking(true)}
      >
        Revoke
      </Button>
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={() => {
          if (!revoke.isPending) {
            setIsAsking(false);
          }
        }}
        title={`Revoke the key ${name}?`}
        description="Whatever signs in with it stops working. This cannot be undone."
        actionLabel="Revoke"
        isActionLoading={revoke.isPending}
        onAction={() => revoke.mutate()}
      />
    </>
  );
}
