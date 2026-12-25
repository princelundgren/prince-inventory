import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading, Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery, type UseQueryResult } from '@tanstack/react-query';
import { useRef, type ReactNode, type RefObject } from 'react';
import { useParams } from 'react-router';
import type { Item } from '../api/generated/model';
import { hasCode } from '../api/request';
import { readWholeNumber } from '../items/item-filter';
import { itemQuery } from '../items/item-query';
import { isThisComputerOnly } from '../items/label';
import { LabelSheet } from '../items/LabelSheet';
import { ItemNotFound, NotLoaded } from './missing-data';
import { useFocusIfLost } from './use-focus-if-lost';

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
      back={{ label: 'Back to item', href: `/items/${id}` }}
      heading={heading}
      items={[item.data]}
      query={item}
    />
  );
}

interface LabelScreenProps {
  back: { label: string; href: string };
  heading: RefObject<HTMLHeadingElement | null>;
  items?: Item[];
  /** The request that gave the items, which may be reading them again. */
  query?: Pick<UseQueryResult, 'isFetching' | 'error'>;
  /** What to show in place of labels. */
  children?: ReactNode;
}

function LabelScreen({ back, heading, items = [], query, children }: LabelScreenProps) {
  useFocusIfLost(heading);
  return (
    <>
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
              {items.length === 1 ? '1 label' : `${items.length} labels`} for{' '}
              {window.location.origin}. Printed labels stop working if this address changes.
            </Text>
            {query?.error && (
              <Banner
                status="warning"
                title="These labels may be out of date"
                description={`The items could not be read again: ${query.error.message}`}
              />
            )}
            {isThisComputerOnly(window.location.hostname) && (
              <Banner
                status="warning"
                title="A phone cannot open these labels"
                description="This address works only on this computer. Before you print, open the app at the address your phone uses."
              />
            )}
          </>
        )}
        {children}
      </VStack>
      {items.length > 0 && <LabelSheet items={items} />}
    </>
  );
}
