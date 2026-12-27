import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { HStack } from '@astryxdesign/core/HStack';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { Link } from '@astryxdesign/core/Link';
import { Pagination } from '@astryxdesign/core/Pagination';
import { Spinner } from '@astryxdesign/core/Spinner';
import { StackItem } from '@astryxdesign/core/Stack';
import { pixel, proportional, Table, type TableColumn } from '@astryxdesign/core/Table';
import { Heading, Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Token } from '@astryxdesign/core/Token';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { useNavigate, useSearchParams } from 'react-router';
import type { PageItem, PageItemItemsItem } from '../api/generated/model';
import { isRefused } from '../api/query-client';
import { FilterError, listAddress, tryReadFilter, type ItemFilter } from '../items/item-filter';
import { ItemFilterBar } from '../items/ItemFilterBar';
import { itemsQuery, PAGE_SIZE } from '../items/items-query';
import { labelsAddress } from '../items/label';
import { QuantityControl } from '../items/QuantityControl';
import { LocationLabel } from '../locations/LocationLabel';
import { locationOptions, locationsQuery, type LocationOption } from '../locations/locations-query';
import { useFocusIfLost } from './use-focus-if-lost';

/** A location, or what to show in its place. */
type ShownLocation = (id: number) => LocationOption | string;

const columns = (shownLocation: ShownLocation): TableColumn<PageItemItemsItem>[] => [
  {
    key: 'name',
    header: 'Name',
    width: proportional(1.7),
    renderCell: ({ id, name, description, archived }) => (
      <VStack>
        <HStack gap={2} vAlign="center" wrap="wrap">
          <Link href={`/items/${id}`} hasUnderline>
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
    ),
  },
  {
    key: 'location_id',
    header: 'Location',
    renderCell: ({ location_id }) => {
      if (location_id === null) {
        return null;
      }
      const location = shownLocation(location_id);
      return typeof location === 'string' ? location : <LocationLabel {...location} />;
    },
  },
  {
    key: 'quantity',
    header: 'Quantity',
    align: 'end',
    width: pixel(124),
    renderCell: (item) => (
      <HStack hAlign="end">
        <QuantityControl item={item} />
      </HStack>
    ),
  },
];

export function ItemsPage() {
  const [params] = useSearchParams();
  const filter = tryReadFilter(params);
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
  return (
    <VStack padding={6} gap={4}>
      <HStack gap={3} vAlign="center" hAlign="between" wrap="wrap">
        <Heading
          level={1}
          ref={heading}
          tabIndex={-1}
          style={{ outline: 'none', overflowWrap: 'anywhere' }}
        >
          {location === undefined ? 'Items' : `Items in ${location.name}`}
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
        <>
          <FilterControls filter={filter} />
          <ItemList
            key={listAddress(filter)}
            filter={filter}
            shownLocation={shownLocation}
            heading={heading}
          />
        </>
      )}
    </VStack>
  );
}

function FilterControls({ filter }: { filter: ItemFilter }) {
  const navigate = useNavigate();
  const show = (changed: ItemFilter) => {
    const address = listAddress(changed);
    void navigate(address, { replace: address === listAddress(filter) });
  };
  return (
    <VStack gap={2}>
      <SearchForm filter={filter} onChange={show} />
      <ItemFilterBar filter={filter} onChange={show} />
    </VStack>
  );
}

interface SearchFormProps {
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
}

function SearchForm({ filter, onChange }: SearchFormProps) {
  const searched = filter.q ?? '';
  const [text, setText] = useState(searched);
  const [lastSearched, setLastSearched] = useState(searched);
  if (searched !== lastSearched) {
    setLastSearched(searched);
    setText(searched);
  }
  const search = (q: string) => onChange({ ...filter, q, offset: undefined });

  return (
    <form
      role="search"
      onSubmit={(event) => {
        event.preventDefault();
        search(text);
      }}
    >
      <HStack gap={2}>
        <StackItem size="fill">
          <TextInput
            type="search"
            label="Search items"
            isLabelHidden
            placeholder="Name, description, tag or field"
            startIcon="search"
            enterKeyHint="search"
            width="100%"
            hasClear
            value={text}
            onChange={(value) => {
              setText(value);
              if (value === '' && searched !== '') {
                search('');
              }
            }}
          />
        </StackItem>
        <Button label="Search" type="submit" />
      </HStack>
    </form>
  );
}

interface ItemListProps {
  filter: ItemFilter;
  shownLocation: ShownLocation;
  heading: RefObject<HTMLHeadingElement | null>;
}

function ItemList({ filter, shownLocation, heading }: ItemListProps) {
  const items = useQuery(itemsQuery(filter));
  useFocusIfLost(heading);

  const isListRefused = items.error !== null && isRefused(items.error);
  if (items.data !== undefined && !isListRefused) {
    return <ItemTable filter={filter} shownLocation={shownLocation} page={items.data} />;
  }
  if (items.isPending) {
    return <Loading heading={heading} />;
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

/** A spinner for the list, which takes over a lost focus to `heading`. */
export function Loading({ heading }: Pick<ItemListProps, 'heading'>) {
  useFocusIfLost(heading);
  return (
    <Center padding={8}>
      <Spinner size="lg" />
    </Center>
  );
}

interface ItemTableProps extends Omit<ItemListProps, 'heading'> {
  page: PageItem;
}

function ItemTable({ filter, shownLocation, page }: ItemTableProps) {
  const { offset: _, ...withoutOffset } = filter;
  const isFiltered = listAddress(withoutOffset) !== '/';
  const announce = useAnnounce();
  useEffect(() => {
    if (page.items.length > 0) {
      announce(page.total === 1 ? '1 item' : `${page.total} items`);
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
      <EmptyState headingLevel={2} title="No items" />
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
      <Table data={page.items} columns={columns(shownLocation)} idKey="id" aria-label="Items" />
      <Pagination
        page={Math.floor(page.offset / PAGE_SIZE) + 1}
        pageSize={PAGE_SIZE}
        totalItems={page.total}
        getPageHref={(number) => listAddress({ ...filter, offset: (number - 1) * PAGE_SIZE })}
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
