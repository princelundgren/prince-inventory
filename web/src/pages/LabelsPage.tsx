import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { HStack } from '@astryxdesign/core/HStack';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { Heading, Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery, type UseQueryResult } from '@tanstack/react-query';
import { useEffect, useRef, type ReactNode, type RefObject } from 'react';
import { useParams, useSearchParams } from 'react-router';
import type { Item } from '../api/generated/model';
import { isRefused } from '../api/query-client';
import { hasCode } from '../api/request';
import { sessionQuery } from '../api/session';
import {
  FilterError,
  listAddress,
  readWholeNumber,
  tryReadFilter,
  type ItemFilter,
} from '../items/item-filter';
import { itemQuery } from '../items/item-query';
import { allItemsQuery } from '../items/items-query';
import { isThisComputerOnly, labelOrigin, labelsAddress } from '../items/label';
import { LabelSheet } from '../items/LabelSheet';
import { FilterProblem, Loading } from './ItemsPage';
import { ItemNotFound, NotLoaded } from './missing-data';
import { PageTitle } from './PageTitle';
import { useFocusIfLost } from './use-focus-if-lost';

/** The labels of every item that the list with the same address shows. */
export function LabelsPage() {
  const [params] = useSearchParams();
  const filter = tryReadFilter(params);
  const heading = useRef<HTMLHeadingElement>(null);
  if (filter instanceof FilterError) {
    return (
      <LabelScreen back={{ label: 'All items', href: '/' }} heading={heading}>
        <FilterProblem message={filter.message} heading={heading} />
      </LabelScreen>
    );
  }
  return <MatchingLabels key={labelsAddress(filter)} filter={filter} heading={heading} />;
}

interface MatchingLabelsProps {
  filter: ItemFilter;
  heading: RefObject<HTMLHeadingElement | null>;
}

function MatchingLabels({ filter, heading }: MatchingLabelsProps) {
  const items = useQuery(allItemsQuery(filter));
  const address = listAddress({ ...filter, offset: undefined });
  const back = { label: 'Back to items', href: address };
  const count = items.data?.length ?? 0;
  const announce = useAnnounce();
  useEffect(() => {
    if (count > 0) {
      announce(labelCount(count));
    }
  }, [announce, count]);

  const isListRefused = items.error !== null && isRefused(items.error);
  const isEmptyAndFailed = count === 0 && items.error !== null;
  if (items.data !== undefined && !isListRefused && !isEmptyAndFailed) {
    return (
      <LabelScreen back={back} heading={heading} items={items.data} query={items}>
        {items.data.length === 0 &&
          (address === '/' ? (
            <EmptyState
              headingLevel={2}
              title="No items"
              description="Add an item to print its label. Archived items are not listed here."
              actions={<Button label="New item" variant="primary" href="/items/new" />}
            />
          ) : (
            <EmptyState
              headingLevel={2}
              title="No items found"
              description="No item matches the search and filters."
              actions={<Button label="Clear search and filters" href="/" />}
            />
          ))}
      </LabelScreen>
    );
  }
  return (
    <LabelScreen back={back} heading={heading}>
      {items.isPending ? (
        <Loading heading={heading} />
      ) : isListRefused && address !== '/' ? (
        <FilterProblem message={items.error.message} heading={heading} />
      ) : (
        <EmptyState
          headingLevel={2}
          title="Could not get the items"
          description={items.error.message}
          actions={<Button label="Try again" onClick={() => void items.refetch()} />}
        />
      )}
    </LabelScreen>
  );
}

/** The label of one item. */
export function ItemLabelPage() {
  const { id = '' } = useParams();
  const number = readWholeNumber(id);
  return number === undefined ? <ItemNotFound /> : <StoredItemLabel key={number} id={number} />;
}

function StoredItemLabel({ id }: { id: number }) {
  const item = useQuery(itemQuery(id));
  const heading = useRef<HTMLHeadingElement>(null);

  if (hasCode(item.error, 'not_found')) {
    return <ItemNotFound />;
  }
  if (item.data === undefined) {
    return <NotLoaded title="Could not get the item" queries={[item]} />;
  }
  return (
    <LabelScreen
      title={`${item.data.name} label`}
      back={{ label: 'Back to item', href: `/items/${id}` }}
      heading={heading}
      items={[item.data]}
      query={item}
    />
  );
}

interface LabelScreenProps {
  /** Names the tab, and so the file when the page is saved as a PDF. */
  title?: string;
  back: { label: string; href: string };
  heading: RefObject<HTMLHeadingElement | null>;
  items?: Item[];
  /** The request that gave the items, which may be reading them again. */
  query?: Pick<UseQueryResult, 'isFetching' | 'error'>;
  /** What to show in place of labels. */
  children?: ReactNode;
}

function LabelScreen({
  title = 'Labels',
  back,
  heading,
  items = [],
  query,
  children,
}: LabelScreenProps) {
  useFocusIfLost(heading);
  const publicUrl = useQuery(sessionQuery).data?.public_url;
  const base = publicUrl ?? labelOrigin(window.location.origin);
  return (
    <>
      <PageTitle page={title} />
      <VStack className="labels-screen" padding={6} gap={4}>
        <HStack gap={3} vAlign="center" hAlign="between" wrap="wrap">
          <Heading level={1} ref={heading} tabIndex={-1} style={{ outline: 'none' }}>
            Labels
          </Heading>
          <HStack gap={2} wrap="wrap">
            <Button label={back.label} href={back.href} />
            <Button
              label="Print"
              variant="primary"
              isDisabled={items.length === 0}
              isLoading={query?.isFetching}
              onClick={() => window.print()}
            />
          </HStack>
        </HStack>
        {items.length > 0 && (
          <>
            <Text style={{ overflowWrap: 'anywhere' }}>
              {labelCount(items.length)} for {base}. Printed labels stop working if this address
              changes.
            </Text>
            {query?.error && (
              <Banner
                status="warning"
                title="These labels may be out of date"
                description={`The items could not be read again: ${query.error.message}`}
              />
            )}
            {!publicUrl && import.meta.env.VITE_DEMO !== '1' && (
              <Banner
                status="warning"
                title="Labels hold this browser's address"
                description="The server has no public URL. Set one with --public-url, so that labels do not depend on the address you open the app at."
              />
            )}
            {isThisComputerOnly(new URL(base).hostname) && (
              <Banner
                status="warning"
                title="A phone cannot open these labels"
                description={
                  publicUrl
                    ? "The server's public URL works only on this computer. Before you print, set one that your phone can open."
                    : 'This address works only on this computer. Before you print, open the app at the address your phone uses.'
                }
              />
            )}
          </>
        )}
        {children}
      </VStack>
      {items.length > 0 && <LabelSheet items={items} base={base} />}
    </>
  );
}

function labelCount(count: number): string {
  return count === 1 ? '1 label' : `${count} labels`;
}
