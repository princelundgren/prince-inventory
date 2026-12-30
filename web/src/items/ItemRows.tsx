import { HStack } from '@astryxdesign/core/HStack';
import { List, ListItem } from '@astryxdesign/core/List';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import type { PageItemItemsItem } from '../api/generated/model';
import type { ShownLocation } from './ItemGallery';
import { ItemThumbnail } from './ItemThumbnail';
import { QuantityControl } from './QuantityControl';

interface ItemRowsProps {
  items: PageItemItemsItem[];
  shownLocation: ShownLocation;
}

/** The List view on a narrow screen, where the table's columns do not fit. */
export function ItemRows({ items, shownLocation }: ItemRowsProps) {
  return (
    <List hasDividers edge="outset" aria-label="Items">
      {items.map((item) => {
        const location = item.location_id === null ? undefined : shownLocation(item.location_id);
        return (
          <ListItem
            key={item.id}
            href={`/items/${item.id}`}
            startContent={
              <ItemThumbnail
                attachmentId={item.primary_image_id}
                picture={item.picture}
                name={item.name}
              />
            }
            label={
              <HStack gap={2} vAlign="center" wrap="wrap">
                <Text weight="semibold" style={{ overflowWrap: 'anywhere' }}>
                  {item.name}
                </Text>
                {item.archived && <Token label="Archived" size="sm" />}
              </HStack>
            }
            description={
              location !== undefined && (
                <Text type="supporting" color="secondary" style={{ overflowWrap: 'anywhere' }}>
                  {typeof location === 'string' ? location : location.path}
                </Text>
              )
            }
            endContent={<QuantityControl item={item} />}
          />
        );
      })}
    </List>
  );
}
