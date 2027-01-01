import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Text } from '@astryxdesign/core/Text';
import { adjustQuantity } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { MinusIcon, PlusIcon } from '../icons';

interface QuantityControlProps {
  item: Pick<Item, 'id' | 'name' | 'quantity'>;
  /** `lg` for the item's own page, `sm` in a list of items. */
  size?: 'sm' | 'lg';
}

/** The quantity of an item between buttons that take one away and add one, each saved at once. */
export function QuantityControl({ item, size = 'sm' }: QuantityControlProps) {
  const announce = useAnnounce();
  const adjust = useWrite(
    (delta: number) => adjustQuantity(item.id, { delta }),
    ({ quantity }) => announce(`Quantity ${quantity}`),
  );
  const isAdjusting = (delta: number) => adjust.isPending && adjust.variables === delta;

  return (
    <HStack gap={size === 'lg' ? 3 : 1} vAlign="center">
      <IconButton
        label={`Take away one: ${item.name}`}
        icon={<Icon icon={MinusIcon} />}
        size={size}
        variant={size === 'lg' ? 'secondary' : 'ghost'}
        isLoading={isAdjusting(-1)}
        isDisabled={item.quantity === 0 || isAdjusting(1)}
        onClick={() => adjust.mutate(-1)}
      />
      <Text
        type={size === 'lg' ? 'large' : 'body'}
        weight={size === 'lg' ? 'bold' : undefined}
        hasTabularNumbers
      >
        {item.quantity}
      </Text>
      <IconButton
        label={`Add one: ${item.name}`}
        icon={<Icon icon={PlusIcon} />}
        size={size}
        variant={size === 'lg' ? 'secondary' : 'ghost'}
        isLoading={isAdjusting(1)}
        isDisabled={isAdjusting(-1)}
        onClick={() => adjust.mutate(1)}
      />
    </HStack>
  );
}
