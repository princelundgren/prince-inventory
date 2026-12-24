import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { SideNav, SideNavItem, SideNavSection } from '@astryxdesign/core/SideNav';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Text } from '@astryxdesign/core/Text';
import { useQuery } from '@tanstack/react-query';
import { useLocation } from 'react-router';
import type { LocationNode } from '../api/generated/model';
import {
  FilterError,
  inLocation,
  listAddress,
  tryReadFilter,
  type ItemFilter,
} from '../items/item-filter';
import { holdsLocation, locationsQuery } from './locations-query';

/** Deeper locations line up, or their names would not fit in the sidebar. */
const MAX_INDENTED_DEPTH = 5;

/** The sidebar: each location leads to its items, with the filters of the list that is open. */
export function LocationNav() {
  const { pathname, search } = useLocation();
  const address = pathname === '/' ? tryReadFilter(new URLSearchParams(search)) : undefined;
  const listed = address instanceof FilterError ? undefined : address;
  const filter = listed ?? {};

  return (
    <SideNav>
      <SideNavSection title="Items" isHeaderHidden>
        <SideNavItem
          label="All items"
          href={listAddress(inLocation(filter, undefined))}
          isSelected={listed !== undefined && listed.location === undefined}
        />
      </SideNavSection>
      <SideNavSection title="Locations">
        <LocationItems filter={filter} />
      </SideNavSection>
    </SideNav>
  );
}

function LocationItems({ filter }: { filter: ItemFilter }) {
  const locations = useQuery(locationsQuery);

  if (locations.data !== undefined) {
    if (locations.data.length === 0) {
      return (
        <Text type="supporting" color="secondary">
          No locations yet
        </Text>
      );
    }
    return locations.data.map((node) => (
      <LocationItem key={node.id} node={node} depth={0} filter={filter} />
    ));
  }
  if (locations.isPending) {
    return (
      <Center padding={4}>
        <Spinner />
      </Center>
    );
  }
  return (
    <EmptyState
      isCompact
      title="Could not get the locations"
      description={locations.error.message}
      actions={<Button label="Try again" onClick={() => void locations.refetch()} />}
    />
  );
}

interface LocationItemProps {
  node: LocationNode;
  depth: number;
  filter: ItemFilter;
}

function LocationItem({ node, depth, filter }: LocationItemProps) {
  const isLeaf = node.children.length === 0;
  const start = isLeaf ? 'var(--spacing-2)' : 'var(--spacing-0)';
  const indent = `${Math.min(depth, MAX_INDENTED_DEPTH)} * var(--spacing-6)`;
  return (
    <SideNavItem
      label={node.name}
      href={listAddress(inLocation(filter, node.id))}
      isSelected={filter.location === node.id}
      collapsible={!isLeaf && { defaultIsCollapsed: !holdsLocation(node, filter.location) }}
      style={{ paddingInlineStart: `calc(${start} + ${indent})` }}
    >
      {isLeaf
        ? undefined
        : node.children.map((child) => (
            <LocationItem key={child.id} node={child} depth={depth + 1} filter={filter} />
          ))}
    </SideNavItem>
  );
}
