import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { List, ListItem } from '@astryxdesign/core/List';
import { Link } from '@astryxdesign/core/Link';
import { Text } from '@astryxdesign/core/Text';
import { deleteField, reorderFields } from '../api/generated/client';
import type { DeleteFieldParams, EntityType, FieldDefinition } from '../api/generated/model';
import { useGuardedDelete } from '../api/use-guarded-delete';
import { useWrite } from '../api/use-write';
import { movedKeys } from './field-order';
import { TYPE_NAMES } from './type-names';

interface FieldListProps {
  entityType: EntityType;
  fields: FieldDefinition[];
}

/** The custom fields of one entity type, which can be opened, moved and deleted. */
export function FieldList({ entityType, fields }: FieldListProps) {
  const announce = useAnnounce();
  const move = useWrite(
    async ({ name, index, by }: { name: string; index: number; by: -1 | 1 }) => {
      await reorderFields(entityType, { keys: movedKeys(fields, index, by) });
      return `Moved ${name} to ${index + by + 1} of ${fields.length}`;
    },
    (moved) => announce(moved),
  );

  return (
    <List hasDividers>
      {fields.map((field, index) => {
        const mover = (by: -1 | 1, label: string, isAtEnd: boolean) => (
          <IconButton
            label={`${label}: ${field.name}`}
            icon={<Icon icon={by === -1 ? 'arrowUp' : 'arrowDown'} />}
            size="sm"
            variant="ghost"
            isDisabled={isAtEnd || move.isPending}
            onClick={() => move.mutate({ name: field.name, index, by })}
          />
        );
        return (
          <ListItem
            key={field.key}
            label={
              <Text style={{ overflowWrap: 'anywhere' }}>
                <Link href={`/settings/fields/${entityType}/${field.key}/edit`}>{field.name}</Link>
              </Text>
            }
            description={
              <Text type="supporting" style={{ overflowWrap: 'anywhere' }}>
                {description(field)}
              </Text>
            }
            endContent={
              <HStack gap={1}>
                {mover(-1, 'Move up', index === 0)}
                {mover(1, 'Move down', index === fields.length - 1)}
                <DeleteButton field={field} />
              </HStack>
            }
          />
        );
      })}
    </List>
  );
}

function description({ key, field_type, unit, multi_choice }: FieldDefinition): string {
  const type = multi_choice ? 'Several choices' : TYPE_NAMES[field_type];
  return `${unit === null ? type : `${type} in ${unit}`} · ${key}`;
}

function DeleteButton({ field }: { field: FieldDefinition }) {
  const announce = useAnnounce();
  const { isAsking, refusal, isDeleting, ask, cancel, confirm } = useGuardedDelete({
    needsConsent: 'field_has_values',
    send: (values: DeleteFieldParams | undefined) =>
      deleteField(field.entity_type, field.key, values),
    onDeleted: () => announce(`Deleted ${field.name}`),
  });

  return (
    <>
      <Button
        label="Delete"
        aria-label={`Delete ${field.name}`}
        size="sm"
        variant="ghost"
        onClick={ask}
      />
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={cancel}
        title={`Delete the field ${field.name}?`}
        description="This cannot be undone. If it has values, you are asked again."
        actionLabel="Delete"
        isActionLoading={isDeleting}
        onAction={() => confirm()}
      />
      <AlertDialog
        isOpen={refusal !== undefined}
        onOpenChange={cancel}
        title={`Delete ${field.name} with its values?`}
        description={`${refusal ?? ''}. This cannot be undone.`}
        actionLabel="Delete with values"
        isActionLoading={isDeleting}
        onAction={() => confirm({ mode: 'discard_values' })}
      />
    </>
  );
}
