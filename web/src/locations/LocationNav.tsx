import { useAppShellMobile } from '@astryxdesign/core/AppShell';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { SideNav, SideNavItem, SideNavSection } from '@astryxdesign/core/SideNav';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Text } from '@astryxdesign/core/Text';
import { VisuallyHidden } from '@astryxdesign/core/VisuallyHidden';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState, type RefObject } from 'react';
import { matchPath, useLocation } from 'react-router';
import type { LocationNode } from '../api/generated/model';
import { PinIcon, PlusIcon } from '../icons';
import {
  FilterError,
  inLocation,
  listAddress,
  readWholeNumber,
  tryReadFilter,
  type ItemFilter,
} from '../items/item-filter';
import { itemQuery } from '../items/item-query';
import { containsLocation, holdsLocation, locationsQuery } from './locations-query';

/** Deeper locations line up, or their names would not fit in the sidebar. */
const MAX_INDENTED_DEPTH = 5;

/** The location to point out: where the open item is, or the open location itself. */
interface Mark {
  id: number;
  /** Changes with the page, and when the open item moves to another location. */
  key: string;
  /** What a screen reader says of the marked location. */
  says: string;
}

function useMark(): Mark | undefined {
  const { pathname } = useLocation();
  const readId = (pattern: string) =>
    readWholeNumber(matchPath(pattern, pathname)?.params.id ?? '');
  const itemId = readId('/items/:id');
  const item = useQuery({ ...itemQuery(itemId ?? 0), enabled: itemId !== undefined });
  const id = itemId === undefined ? readId('/locations/:id') : item.data?.location_id;
  if (id === undefined || id === null) {
    return undefined;
  }
  const says = itemId === undefined ? 'this location' : 'the item is here';
  return { id, key: `${pathname}:${id}`, says };
}

/**
 * The sidebar: each location leads to its items, with the filters of the list that is open. On the
 * page of an item or a location, the tree opens to that place, marks it and scrolls it into view.
 */
export function LocationNav() {
  const { pathname, search } = useLocation();
  const address = pathname === '/' ? tryReadFilter(new URLSearchParams(search)) : undefined;
  const listed = address instanceof FilterError ? undefined : address;
  const filter = listed ?? {};
  const { closeMobileNav } = useAppShellMobile();
  const mark = useMark();

  return (
    <SideNav>
      <SideNavSection title="Items" isHeaderHidden>
        <SideNavItem
          label="All items"
          href={listAddress(inLocation(filter, undefined))}
          isSelected={listed !== undefined && listed.location === undefined}
        />
      </SideNavSection>
      <SideNavSection
        title="Locations"
        endContent={
          <IconButton
            label="New location"
            icon={<Icon icon={PlusIcon} />}
            size="sm"
            variant="ghost"
            href="/locations/new"
            onClick={closeMobileNav}
          />
        }
      >
        <LocationItems filter={filter} mark={mark} />
      </SideNavSection>
    </SideNav>
  );
}

function LocationItems({ filter, mark }: { filter: ItemFilter; mark: Mark | undefined }) {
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
      <LocationItem key={node.id} node={node} depth={0} filter={filter} mark={mark} />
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
  mark: Mark | undefined;
}

function LocationItem({ node, depth, filter, mark }: LocationItemProps) {
  const isLeaf = node.children.length === 0;
  const start = isLeaf ? 'var(--spacing-2)' : 'var(--spacing-0)';
  const indent = `${Math.min(depth, MAX_INDENTED_DEPTH)} * var(--spacing-6)`;
  const isMarked = mark?.id === node.id;
  const leadsToMark = mark !== undefined && containsLocation(node, mark.id);
  const [isOpen, setIsOpen] = useState(
    () => holdsLocation(node, filter.location) || leadsToMark,
  );
  // Opened during render, once per mark, so that the branch can be collapsed again afterwards.
  // A branch that does not lead there yet stores nothing, so it opens when the tree catches up.
  const openKey = leadsToMark ? mark.key : undefined;
  const [openedFor, setOpenedFor] = useState(openKey);
  if (openedFor !== openKey) {
    setOpenedFor(openKey);
    if (openKey !== undefined) {
      setIsOpen(true);
    }
  }
  const row = useRef<HTMLElement>(null);
  useScrollIntoView(row, isMarked ? mark.key : undefined);

  return (
    <SideNavItem
      ref={row}
      label={node.name}
      href={listAddress(inLocation(filter, node.id))}
      isSelected={filter.location === node.id}
      collapsible={
        !isLeaf && {
          isCollapsed: !isOpen,
          onCollapsedChange: (isCollapsed) => setIsOpen(!isCollapsed),
        }
      }
      endContent={
        isMarked && (
          <>
            <Icon icon={PinIcon} size="sm" color="inherit" />
            <VisuallyHidden>, {mark.says}</VisuallyHidden>
          </>
        )
      }
      style={{
        paddingInlineStart: `calc(${start} + ${indent})`,
        ...(isMarked && {
          // Filled, which neither hover nor the selected row is.
          backgroundColor: 'var(--color-accent)',
          color: 'var(--color-on-accent)',
          borderRadius: 'var(--radius-element)',
          fontWeight: 'var(--font-weight-semibold)',
        }),
      }}
    >
      {isLeaf
        ? undefined
        : node.children.map((child) => (
            <LocationItem
              key={child.id}
              node={child}
              depth={depth + 1}
              filter={filter}
              mark={mark}
            />
          ))}
    </SideNavItem>
  );
}

/**
 * Scrolls the element into view when `key` is new, after the branch and the drawer around it have
 * stopped moving. Focus stays where it is.
 */
function useScrollIntoView(ref: RefObject<HTMLElement | null>, key: string | undefined) {
  useEffect(() => {
    const element = ref.current;
    if (key === undefined || element === null) {
      return undefined;
    }
    let isStale = false;
    // A frame later the transitions have started, so they can be waited for.
    const frame = requestAnimationFrame(() => {
      const moving = document
        .getAnimations()
        .filter(
          ({ effect }) => effect instanceof KeyframeEffect && effect.target?.contains(element),
        );
      void Promise.allSettled(moving.map((animation) => animation.finished)).then(() => {
        if (!isStale) {
          element.scrollIntoView({ block: 'nearest' });
        }
      });
    });
    return () => {
      isStale = true;
      cancelAnimationFrame(frame);
    };
  }, [ref, key]);
}
