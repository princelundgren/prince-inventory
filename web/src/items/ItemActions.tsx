import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { useState } from 'react';
import { deleteItem, patchItem } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { useLeaveDeleted } from '../pages/use-leave-deleted';

export function ItemActions({ item }: { item: Item }) {
  const announce = useAnnounce();
  const archive = useWrite(
    () => patchItem(item.id, { archived: !item.archived }),
    ({ archived }) => announce(archived ? 'Archived' : 'Unarchived'),
  );

  return (
    <HStack gap={6} justify="between" wrap="wrap">
      <HStack gap={2} wrap="wrap">
        <Button label="Edit" href={`/items/${item.id}/edit`} />
        <Button label="Print label" href={`/items/${item.id}/label`} />
        <Button
          label={item.archived ? 'Unarchive' : 'Archive'}
          isLoading={archive.isPending}
          onClick={() => archive.mutate()}
        />
      </HStack>
      <DeleteButton item={item} />
    </HStack>
  );
}

function DeleteButton({ item }: { item: Item }) {
  const [isAsking, setIsAsking] = useState(false);
  const leave = useLeaveDeleted(item.name);
  const remove = useWrite(() => deleteItem(item.id), leave);

  return (
    <>
      <Button label="Delete" variant="destructive" onClick={() => setIsAsking(true)} />
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={(isOpen) => {
          if (!remove.isPending) {
            setIsAsking(isOpen);
          }
        }}
        title={`Delete ${item.name}?`}
        description="Its files and comments are deleted too. This cannot be undone."
        actionLabel="Delete"
        isActionLoading={remove.isPending}
        onAction={() => remove.mutate(undefined, { onError: () => setIsAsking(false) })}
      />
    </>
  );
}
