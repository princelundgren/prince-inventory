import { BreadcrumbItem, Breadcrumbs } from '@astryxdesign/core/Breadcrumbs';
import { Text } from '@astryxdesign/core/Text';
import { useQuery } from '@tanstack/react-query';
import { inLocation, listAddress } from '../items/item-filter';
import { locationPath, locationsQuery } from './locations-query';

/** The location after the ones that contain it, each leading to its items. */
export function LocationTrail({ id }: { id: number }) {
  const { data: tree, isPending } = useQuery(locationsQuery);
  const path = locationPath(tree ?? [], id);

  if (path.length === 0) {
    return isPending ? '…' : 'Unknown';
  }
  return (
    <Breadcrumbs label="Location" style={{ overflowWrap: 'anywhere' }}>
      {path.map((location) => (
        <BreadcrumbItem
          key={location.id}
          href={listAddress(inLocation({}, location.id))}
          isCurrent={false}
        >
          {/* Coloured and underlined as the app's other links, which a crumb is not by itself. */}
          <Text type="inherit" color="accent" style={{ textDecoration: 'underline' }}>
            {location.name}
          </Text>
        </BreadcrumbItem>
      ))}
    </Breadcrumbs>
  );
}
