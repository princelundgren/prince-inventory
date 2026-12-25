import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Text } from '@astryxdesign/core/Text';
import { adjustQuantity } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { MinusIcon, PlusIcon } from '../icons';

/** The quantity of an item between buttons that take one away and add one. */
export function QuantityControl({ item }: { item: Pick<Item, 'id' | 'name' | 'quantity'> }) {
  const announce = useAnnounce();
  const adjust = useWrite(
    (delta: number) => adjustQuantity(item.id, { delta }),
    ({ quantity }) => announce(`Quantity ${quantity}`),
  );
  const isAdjusting = (delta: number) => adjust.isPending && adjust.variables === delta;

  return (
    <HStack gap={1} vAlign="center">
      <IconButton
        label={`Take away one: ${item.name}`}
        icon={<Icon icon={MinusIcon} />}
        size="sm"
        variant="ghost"
        isLoading={isAdjusting(-1)}
        isDisabled={item.quantity === 0 || isAdjusting(1)}
        onClick={() => adjust.mutate(-1)}
      />
      <Text hasTabularNumbers>{item.quantity}</Text>
      <IconButton
        label={`Add one: ${item.name}`}
        icon={<Icon icon={PlusIcon} />}
        size="sm"
        variant="ghost"
        isLoading={isAdjusting(1)}
        isDisabled={isAdjusting(-1)}
        onClick={() => adjust.mutate(1)}
      />
    </HStack>
  );
}
