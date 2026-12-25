import { Button } from '@astryxdesign/core/Button';
import { DialogHeader } from '@astryxdesign/core/Dialog';
import { HStack } from '@astryxdesign/core/HStack';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { RadioList, RadioListItem } from '@astryxdesign/core/RadioList';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useMemo, useState } from 'react';
import type { DeleteLocationParams, Location } from '../api/generated/model';
import { locationsQuery, withoutLocation } from './locations-query';
import { LocationSelector } from './LocationSelector';

interface LocationContentsProps {
  location: Location;
  refusal: string;
  isDeleting: boolean;
  onDelete: (params: DeleteLocationParams) => void;
  onCancel: () => void;
}

/** Asks where the items and locations go that are in a location to be deleted. */
export function LocationContents({
  location,
  refusal,
  isDeleting,
  onDelete,
  onCancel,
}: LocationContentsProps) {
  const [mode, setMode] = useState<string>('unlink');
  const [target, setTarget] = useState('');
  const { data: tree, isSuccess, isError } = useQuery(locationsQuery);
  const others = useMemo(() => withoutLocation(tree ?? [], location.id), [tree, location.id]);
  const whyNoOther = isSuccess
    ? 'There is no other location.'
    : isError
      ? 'Could not get the other locations.'
      : undefined;
  const isMoving = mode === 'reassign_to';

  return (
    <Layout
      header={
        <DialogHeader title={`What happens to what is in ${location.name}?`} subtitle={refusal} />
      }
      content={
        <LayoutContent>
          <VStack gap={4}>
            <RadioList
              label="Items and locations in it"
              isLabelHidden
              value={mode}
              onChange={setMode}
              isDisabled={isDeleting}
            >
              <RadioListItem
                value="unlink"
                label="Keep them without it"
                description="The items are in no location. The locations move up one level."
              />
              <RadioListItem
                value="reassign_to"
                label="Move them to another location"
                description={others.length === 0 ? whyNoOther : undefined}
                isDisabled={others.length === 0}
              />
            </RadioList>
            {isMoving && (
              <LocationSelector
                label="Move to"
                tree={others}
                value={target}
                onChange={setTarget}
                placeholder="Choose a location"
              />
            )}
          </VStack>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button label="Cancel" variant="ghost" isDisabled={isDeleting} onClick={onCancel} />
            <Button
              label="Delete location"
              variant="destructive"
              isLoading={isDeleting}
              isDisabled={isMoving && target === ''}
              onClick={() =>
                onDelete(isMoving ? { mode, target: Number(target) } : { mode: 'unlink' })
              }
            />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}
