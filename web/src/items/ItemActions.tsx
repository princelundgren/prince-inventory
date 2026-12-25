import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { useToast } from '@astryxdesign/core/Toast';
import { useEffect, useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import { deleteItem, patchItem } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { useWrite } from '../api/use-write';

export function ItemActions({ item }: { item: Item }) {
  const announce = useAnnounce();
  const archive = useWrite(
    () => patchItem(item.id, { archived: !item.archived }),
    ({ archived }) => announce(archived ? 'Archived' : 'Unarchived'),
  );

  return (
    <HStack gap={2}>
      <Button
        label={item.archived ? 'Unarchive' : 'Archive'}
        isLoading={archive.isPending}
        onClick={() => archive.mutate()}
      />
      <DeleteButton item={item} />
    </HStack>
  );
}

function DeleteButton({ item }: { item: Item }) {
  const [isAsking, setIsAsking] = useState(false);
  const isOnPage = useIsMounted();
  const navigate = useNavigate();
  const showToast = useToast();
  const remove = useWrite(
    () => deleteItem(item.id),
    async () => {
      // Before the data is read again, or this page would show that the item is not found.
      if (isOnPage.current) {
        await navigate('/', { replace: true, flushSync: true });
      }
      showToast({ body: `Deleted ${item.name}` });
    },
  );

  return (
    <>
      <Button label="Delete" onClick={() => setIsAsking(true)} />
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={(isOpen) => {
          if (!remove.isPending) {
            setIsAsking(isOpen);
          }
        }}
        title={`Delete ${item.name}?`}
        description="Its files are deleted too. This cannot be undone."
        actionLabel="Delete"
        isActionLoading={remove.isPending}
        onAction={() => remove.mutate(undefined, { onError: () => setIsAsking(false) })}
      />
    </>
  );
}

function useIsMounted() {
  const isMounted = useRef(false);
  useEffect(() => {
    isMounted.current = true;
    return () => {
      isMounted.current = false;
    };
  }, []);
  return isMounted;
}
