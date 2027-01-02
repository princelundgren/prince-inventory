import { Spinner } from '@astryxdesign/core/Spinner';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { LocationSelector } from '../locations/LocationSelector';
import { locationsQuery } from '../locations/locations-query';
import { inLocation } from './item-filter';
import type { BuiltInPanelProps } from './NamePanel';
import { PanelHeader } from './PanelHeader';

/** One location, with what is inside it: the same filter as choosing it in the navigation. */
export function LocationPanel({ filter, onChange, headerStart }: BuiltInPanelProps) {
  const tree = useQuery(locationsQuery);
  return (
    <VStack gap={3}>
      <PanelHeader title="Location" headerStart={headerStart} />
      {tree.isPending ? (
        <Spinner size="sm" />
      ) : tree.isLoadingError ? (
        <Text type="supporting" color="secondary">
          Could not load the locations.
        </Text>
      ) : (
        <LocationSelector
          label="Location"
          tree={tree.data}
          value={filter.location?.toString() ?? ''}
          onChange={(location) =>
            onChange(inLocation(filter, location === '' ? undefined : Number(location)))
          }
          placeholder="Anywhere"
        />
      )}
    </VStack>
  );
}
