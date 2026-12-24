import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { HStack } from '@astryxdesign/core/HStack';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { Pagination } from '@astryxdesign/core/Pagination';
import { Spinner } from '@astryxdesign/core/Spinner';
import { StackItem } from '@astryxdesign/core/Stack';
import { proportional, Table, type TableColumn } from '@astryxdesign/core/Table';
import { Heading, Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState, type RefObject } from 'react';
import { useNavigate, useSearchParams } from 'react-router';
import type { PageItem, PageItemItemsItem } from '../api/generated/model';
import { isRefused } from '../api/query-client';
import { FilterError, listAddress, readFilter, type ItemFilter } from '../items/item-filter';
import { itemsQuery, PAGE_SIZE } from '../items/items-query';

const COLUMNS: TableColumn<PageItemItemsItem>[] = [
  {
    key: 'name',
    header: 'Name',
    width: proportional(3),
    renderCell: ({ name, description }) => (
      <VStack>
        <Text>{name}</Text>
        {description !== '' && (
          <Text type="supporting" color="secondary" maxLines={1}>
            {description}
          </Text>
        )}
      </VStack>
    ),
  },
  {
    key: 'quantity',
    header: 'Quantity',
    align: 'end',
    renderCell: ({ quantity }) => <Text hasTabularNumbers>{quantity}</Text>,
  },
];

export function ItemsPage() {
  const [params] = useSearchParams();
  const filter = tryReadFilter(params);
  const heading = useRef<HTMLHeadingElement>(null);
  return (
    <VStack padding={6} gap={4}>
      <Heading level={1} ref={heading} tabIndex={-1} style={{ outline: 'none' }}>
        Items
      </Heading>
      {filter instanceof FilterError ? (
        <FilterProblem message={filter.message} />
      ) : (
        <>
          <SearchForm filter={filter} />
          <ItemList key={listAddress(filter)} filter={filter} heading={heading} />
        </>
      )}
    </VStack>
  );
}

function tryReadFilter(params: URLSearchParams): ItemFilter | FilterError {
  try {
    return readFilter(params);
  } catch (error) {
    if (error instanceof FilterError) {
      return error;
    }
    throw error;
  }
}

function SearchForm({ filter }: { filter: ItemFilter }) {
  const navigate = useNavigate();
  const searched = filter.q ?? '';
  const [text, setText] = useState(searched);
  const [lastSearched, setLastSearched] = useState(searched);
  if (searched !== lastSearched) {
    setLastSearched(searched);
    setText(searched);
  }
  const search = (q: string) => {
    const address = listAddress({ ...filter, q, offset: undefined });
    void navigate(address, { replace: address === listAddress(filter) });
  };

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

/** Focuses the heading, which also scrolls to it, if the control that had the focus went away. */
function useFocusIfLost(heading: RefObject<HTMLHeadingElement | null>) {
  useEffect(() => {
    if (document.activeElement === document.body) {
      heading.current?.focus();
    }
  }, [heading]);
}

interface ItemListProps {
  filter: ItemFilter;
  heading: RefObject<HTMLHeadingElement | null>;
}

function ItemList({ filter, heading }: ItemListProps) {
  const items = useQuery(itemsQuery(filter));
  useFocusIfLost(heading);

  if (items.data !== undefined) {
    return <ItemTable filter={filter} page={items.data} />;
  }
  if (items.isPending) {
    return <Loading heading={heading} />;
  }
  if (isRefused(items.error) && listAddress(filter) !== '/') {
    return <FilterProblem message={items.error.message} />;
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

function Loading({ heading }: Pick<ItemListProps, 'heading'>) {
  useFocusIfLost(heading);
  return (
    <Center padding={8}>
      <Spinner size="lg" />
    </Center>
  );
}

function ItemTable({ filter, page }: { filter: ItemFilter; page: PageItem }) {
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
      <Table data={page.items} columns={COLUMNS} idKey="id" aria-label="Items" />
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

function FilterProblem({ message }: { message: string }) {
  return (
    <EmptyState
      headingLevel={2}
      title="This list cannot be shown"
      description={message}
      actions={<Button label="Clear search and filters" href="/" />}
    />
  );
}
