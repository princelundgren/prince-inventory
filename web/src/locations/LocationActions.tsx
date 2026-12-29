import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { Dialog } from '@astryxdesign/core/Dialog';
import { HStack } from '@astryxdesign/core/HStack';
import { deleteLocation } from '../api/generated/client';
import type { DeleteLocationParams, Location } from '../api/generated/model';
import { useGuardedDelete } from '../api/use-guarded-delete';
import { inLocation, listAddress } from '../items/item-filter';
import { useLeaveDeleted } from '../pages/use-leave-deleted';
import { LocationContents } from './LocationContents';

export function LocationActions({ location }: { location: Location }) {
  return (
    <HStack gap={6} justify="between" wrap="wrap">
      <HStack gap={2} wrap="wrap">
        <Button label="Edit" href={`/locations/${location.id}/edit`} />
        <Button label="Show items" href={listAddress(inLocation({}, location.id))} />
      </HStack>
      <DeleteButton location={location} />
    </HStack>
  );
}

function DeleteButton({ location }: { location: Location }) {
  const { isAsking, refusal, isDeleting, ask, cancel, confirm } = useGuardedDelete({
    needsConsent: 'not_empty',
    send: (contents: DeleteLocationParams | undefined) => deleteLocation(location.id, contents),
    onDeleted: useLeaveDeleted(location.name),
  });

  return (
    <>
      <Button label="Delete" variant="destructive" onClick={ask} />
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={cancel}
        title={`Delete ${location.name}?`}
        description="Its files and comments are deleted too. This cannot be undone."
        actionLabel="Delete"
        isActionLoading={isDeleting}
        onAction={() => confirm()}
      />
      <Dialog isOpen={refusal !== undefined} onOpenChange={cancel} purpose="form" width={480}>
        {refusal !== undefined && (
          <LocationContents
            location={location}
            refusal={refusal}
            isDeleting={isDeleting}
            onDelete={confirm}
            onCancel={cancel}
          />
        )}
      </Dialog>
    </>
  );
}
