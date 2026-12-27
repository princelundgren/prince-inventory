import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import type { LocationOption } from './locations-query';

/** A location's name, and below it where it is, which tells apart two with the same name. */
export function LocationLabel({ name, containers }: Pick<LocationOption, 'name' | 'containers'>) {
  return (
    <VStack style={{ overflowWrap: 'anywhere' }}>
      <Text weight="medium">{name}</Text>
      {containers !== '' && (
        <Text type="supporting" color="secondary">
          {containers}
        </Text>
      )}
    </VStack>
  );
}
