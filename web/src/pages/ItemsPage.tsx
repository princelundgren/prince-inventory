import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { HStack } from '@astryxdesign/core/HStack';
import { useAnnounce, useMediaQuery } from '@astryxdesign/core/hooks';
import { Icon } from '@astryxdesign/core/Icon';
import { Link } from '@astryxdesign/core/Link';
import { Pagination } from '@astryxdesign/core/Pagination';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Table, type TableColumn } from '@astryxdesign/core/Table';
import { Heading, Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery, type UseQueryResult } from '@tanstack/react-query';
import {
  startTransition,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from 'react';
import { useNavigate, useSearchParams } from 'react-router';
import type { PageItem, PageItemItemsItem } from '../api/generated/model';
import { isRefused } from '../api/query-client';
import { GridIcon, ListIcon } from '../icons';
import { itemCount } from '../items/filter-sheet';
import { ITEM_COLUMNS } from '../items/item-columns';
import { FilterError, listAddress, tryReadFilter, type ItemFilter } from '../items/item-filter';
import { ItemFilterBar } from '../items/ItemFilterBar';
import { ItemGallery, type ShownLocation } from '../items/ItemGallery';
import { ItemRows } from '../items/ItemRows';
import { ItemsSkeleton } from '../items/ItemsSkeleton';
import { ItemThumbnail } from '../items/ItemThumbnail';
import { itemsQuery } from '../items/items-query';
import {
  alignOffsetForPageSize,
  isItemsView,
  pageSizeForView,
  readItemsView,
  writeItemsView,
  type ItemsView,
} from '../items/items-view';
import { labelsAddress } from '../items/label';
import { NARROW } from '../items/narrow-window';
import { QuantityControl } from '../items/QuantityControl';
import { rowLink } from '../items/row-link';
import { isTextOnlyChange } from '../items/search-text';
import { LocationLabel } from '../locations/LocationLabel';
import { locationOptions, locationsQuery } from '../locations/locations-query';
import { LoadingRegion } from './LoadingRegion';
import { PageCard, PageColumn } from './PageColumn';
import { PageTitle } from './PageTitle';
import { useFocusIfLost } from './use-focus-if-lost';

const columns = (shownLocation: ShownLocation): TableColumn<PageItemItemsItem>[] => [
  {
    ...ITEM_COLUMNS.name,
    renderCell: ({ id, name, description, archived, primary_image_id, picture }) => (
      <HStack gap={3} vAlign="center">
        <ItemThumbnail attachmentId={primary_image_id} picture={picture} name={name} />
        <VStack style={{ minWidth: 0 }}>
          <HStack gap={2} vAlign="center" wrap="wrap">
            <Link
              href={`/items/${id}`}
              color="primary"
              weight="semibold"
              // The row is the hover cue, so the name takes no underline of its own.
              style={{ textDecoration: 'none' }}
            >
              {name}
            </Link>
            {archived && <Token label="Archived" size="sm" />}
          </HStack>
          {description !== '' && (
            <Text type="supporting" color="secondary" maxLines={1}>
              {description}
            </Text>
          )}
        </VStack>
      </HStack>
    ),
  },
  {
    ...ITEM_COLUMNS.location,
    renderCell: ({ location_id }) => {
      if (location_id === null) {
        return null;
      }
      const location = shownLocation(location_id);
      return typeof location === 'string' ? location : <LocationLabel {...location} />;
    },
  },
  {
    ...ITEM_COLUMNS.quantity,
    renderCell: (item) => (
      <HStack hAlign="end">
        <QuantityControl item={item} />
      </HStack>
    ),
  },
];

export function ItemsPage() {
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const filter = tryReadFilter(params);
  const [view, setView] = useState<ItemsView>(() => readItemsView());
  const heading = useRef<HTMLHeadingElement>(null);
  const { data: tree, isPending } = useQuery(locationsQuery);
  const locations = useMemo(
    () => new Map(locationOptions(tree ?? []).map((location) => [location.id, location])),
    [tree],
  );
  const shownLocation = (id: number) => locations.get(id) ?? (isPending ? '…' : 'Unknown');
  const id = filter instanceof FilterError ? undefined : filter.location;
  const name = id === undefined ? undefined : locations.get(id)?.name;
  const location = name === undefined ? undefined : { id, name };
  const title = location === undefined ? 'Items' : `Items in ${location.name}`;

  const handleViewChange = (next: string) => {
    if (!isItemsView(next) || next === view) {
      return;
    }
    writeItemsView(next);
    if (!(filter instanceof FilterError) && filter.offset !== undefined) {
      // A transition, to render together with the navigation: otherwise the new view would first
      // request the page at the old offset.
      startTransition(() => setView(next));
      void navigate(listAddress({ ...filter, offset: undefined }));
    } else {
      setView(next);
    }
  };

  return (
    <PageColumn maxWidth={960}>
      <PageTitle page={title} />
      <PageCard>
        <VStack gap={4}>
          <HStack gap={3} vAlign="center" hAlign="between" wrap="wrap">
            <Heading
              level={1}
              ref={heading}
              tabIndex={-1}
              style={{ outline: 'none', overflowWrap: 'anywhere' }}
            >
              {title}
            </Heading>
            <HStack gap={2} wrap="wrap">
              {location !== undefined && (
                <Button label="Location details" href={`/locations/${location.id}`} />
              )}
              {!(filter instanceof FilterError) && (
                <Button label="Print labels" href={labelsAddress(filter)} />
              )}
              <Button
                label="New item"
                variant="primary"
                href={location === undefined ? '/items/new' : `/items/new?location=${location.id}`}
              />
            </HStack>
          </HStack>
          {filter instanceof FilterError ? (
            <FilterProblem message={filter.message} heading={heading} />
          ) : (
            <ItemsBody
              filter={filter}
              view={view}
              onViewChange={handleViewChange}
              shownLocation={shownLocation}
              heading={heading}
            />
          )}
        </VStack>
      </PageCard>
    </PageColumn>
  );
}

interface ItemsBodyProps {
  filter: ItemFilter;
  view: ItemsView;
  onViewChange: (view: string) => void;
  shownLocation: ShownLocation;
  heading: RefObject<HTMLHeadingElement | null>;
}

function ItemsBody({ filter, view, onViewChange, shownLocation, heading }: ItemsBodyProps) {
  const pageSize = pageSizeForView(view);
  const offset = alignOffsetForPageSize(filter.offset, pageSize);
  const alignedFilter = offset === filter.offset ? filter : { ...filter, offset };
  const items = useQuery(itemsQuery(alignedFilter, pageSize));
  const isListRefused = items.error !== null && isRefused(items.error);
  const total = items.data !== undefined && !isListRefused ? items.data.total : undefined;

  const isNarrow = useMediaQuery(NARROW);
  const listControls = (
    <>
      <Text type="supporting" color="secondary">
        {!total ? '' : itemCount(total)}
      </Text>
      <SegmentedControl label="Items view" size="sm" value={view} onChange={onViewChange}>
        <SegmentedControlItem
          value="list"
          label="List"
          icon={<Icon icon={ListIcon} size="sm" />}
        />
        <SegmentedControlItem
          value="gallery"
          label="Gallery"
          icon={<Icon icon={GridIcon} size="sm" />}
        />
      </SegmentedControl>
    </>
  );

  return (
    <>
      <FilterControls filter={filter} total={total} rowEnd={listControls} />
      {isNarrow && (
        <HStack gap={3} vAlign="center" hAlign="between" wrap="wrap">
          {listControls}
        </HStack>
      )}
      <ItemList
        // The search is left out, so that the rows stay while it is typed.
        key={listAddress({ ...alignedFilter, q: undefined })}
        filter={alignedFilter}
        view={view}
        pageSize={pageSize}
        items={items}
        isListRefused={isListRefused}
        shownLocation={shownLocation}
        heading={heading}
      />
    </>
  );
}

function FilterControls({
  filter,
  total,
  rowEnd,
}: {
  filter: ItemFilter;
  total: number | undefined;
  rowEnd: ReactNode;
}) {
  const navigate = useNavigate();
  const show = (changed: ItemFilter) => {
    // Typing replaces the history entry, so that Back leaves the search.
    void navigate(listAddress(changed), { replace: isTextOnlyChange(filter, changed) });
  };
  return <ItemFilterBar filter={filter} total={total} onChange={show} rowEnd={rowEnd} />;
}

interface ItemListProps {
  filter: ItemFilter;
  view: ItemsView;
  pageSize: number;
  items: UseQueryResult<PageItem>;
  isListRefused: boolean;
  shownLocation: ShownLocation;
  heading: RefObject<HTMLHeadingElement | null>;
}

function ItemList({
  filter,
  view,
  pageSize,
  items,
  isListRefused,
  shownLocation,
  heading,
}: ItemListProps) {
  useFocusIfLost(heading);
  const isNarrow = useMediaQuery(NARROW);

  if (items.data !== undefined && !isListRefused) {
    return (
      <ItemResults
        filter={filter}
        view={view}
        isNarrow={isNarrow}
        pageSize={pageSize}
        shownLocation={shownLocation}
        page={items.data}
      />
    );
  }
  if (items.isPending || items.error === null) {
    return <ListSkeleton heading={heading} view={view} isNarrow={isNarrow} />;
  }
  if (isListRefused && listAddress(filter) !== '/') {
    return <FilterProblem message={items.error.message} heading={heading} />;
  }
  return (
    <EmptyState
      headingLevel={2}
      title="Could not get the items"
      description={items.error.message}
      actions={<Button label="Try again" onClick={() => void items.refetch()} />}
    />
  );
}

interface ListSkeletonProps extends Pick<ItemListProps, 'heading' | 'view'> {
  isNarrow: boolean;
}

/** The outline of the list, which takes over a lost focus to `heading`. */
function ListSkeleton({ heading, view, isNarrow }: ListSkeletonProps) {
  useFocusIfLost(heading);
  return (
    <LoadingRegion>
      <ItemsSkeleton view={view} isNarrow={isNarrow} />
    </LoadingRegion>
  );
}

/** A spinner for a page without a skeleton, which takes over a lost focus to `heading`. */
export function Loading({ heading }: Pick<ItemListProps, 'heading'>) {
  useFocusIfLost(heading);
  return (
    <Center padding={8}>
      <Spinner size="lg" />
    </Center>
  );
}

interface ItemResultsProps {
  filter: ItemFilter;
  view: ItemsView;
  isNarrow: boolean;
  pageSize: number;
  shownLocation: ShownLocation;
  page: PageItem;
}

function ItemResults({ filter, view, isNarrow, pageSize, shownLocation, page }: ItemResultsProps) {
  const { offset: _, ...withoutOffset } = filter;
  const isFiltered = listAddress(withoutOffset) !== '/';
  const announce = useAnnounce();
  useEffect(() => {
    if (page.items.length > 0) {
      announce(itemCount(page.total));
    }
  }, [announce, page.items.length, page.total]);

  if (page.total === 0) {
    return isFiltered ? (
      <EmptyState
        headingLevel={2}
        title="No items found"
        description="No item matches the search and filters."
        actions={<Button label="Clear search and filters" href="/" />}
      />
    ) : (
      <EmptyState
        headingLevel={2}
        title="No items"
        description="Add what you own, with how many there are and where it is kept. Archived items are not listed here."
        actions={<Button label="New item" variant="primary" href="/items/new" />}
      />
    );
  }
  if (page.items.length === 0) {
    return (
      <EmptyState
        headingLevel={2}
        title="No items on this page"
        description="The list ends before it."
        actions={<Button label="First page" href={listAddress(withoutOffset)} />}
      />
    );
  }
  return (
    <VStack gap={4}>
      {view === 'gallery' ? (
        <ItemGallery items={page.items} shownLocation={shownLocation} />
      ) : isNarrow ? (
        <ItemRows items={page.items} shownLocation={shownLocation} />
      ) : (
        <Table
          data={page.items}
          columns={columns(shownLocation)}
          idKey="id"
          aria-label="Items"
          hasHover
          plugins={{ rowLink }}
        />
      )}
      <Pagination
        page={Math.floor(page.offset / pageSize) + 1}
        pageSize={pageSize}
        totalItems={page.total}
        getPageHref={(number) => listAddress({ ...filter, offset: (number - 1) * pageSize })}
        onChange={() => {}}
      />
    </VStack>
  );
}

interface FilterProblemProps extends Pick<ItemListProps, 'heading'> {
  message: string;
}

/** Why the address cannot be shown, with a way to the unfiltered list. */
export function FilterProblem({ message, heading }: FilterProblemProps) {
  useFocusIfLost(heading);
  return (
    <EmptyState
      headingLevel={2}
      title="This list cannot be shown"
      description={message}
      actions={<Button label="Clear search and filters" href="/" />}
    />
  );
}
