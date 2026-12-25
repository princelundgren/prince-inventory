import { BreadcrumbItem, Breadcrumbs } from '@astryxdesign/core/Breadcrumbs';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { HStack } from '@astryxdesign/core/HStack';
import { Link } from '@astryxdesign/core/Link';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Heading, Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useRef, type ReactNode } from 'react';
import { useParams } from 'react-router';
import type { FieldDefinition, Item, Tag } from '../api/generated/model';
import { hasCode } from '../api/request';
import { itemFieldsQuery } from '../fields/fields-query';
import { shownFields, type ShownValue } from '../items/field-values';
import { ItemActions } from '../items/ItemActions';
import { inLocation, listAddress, readWholeNumber } from '../items/item-filter';
import { itemQuery, itemTagsQuery } from '../items/item-query';
import { QuantityControl } from '../items/QuantityControl';
import { locationPath, locationsQuery } from '../locations/locations-query';
import { useFocusIfLost } from './use-focus-if-lost';

export function ItemPage() {
  const { id = '' } = useParams();
  const number = readWholeNumber(id);
  return number === undefined ? <ItemNotFound /> : <StoredItem key={number} id={number} />;
}

function StoredItem({ id }: { id: number }) {
  const item = useQuery(itemQuery(id));
  const tags = useQuery(itemTagsQuery(id));
  const fields = useQuery(itemFieldsQuery);

  if ([item, tags].some(({ error }) => hasCode(error, 'not_found'))) {
    return <ItemNotFound />;
  }
  if (item.data !== undefined && tags.data !== undefined && fields.data !== undefined) {
    return <ItemDetails item={item.data} tags={tags.data} fields={fields.data} />;
  }
  const failed = [item, tags, fields].filter(({ isLoadingError }) => isLoadingError);
  if (failed.length === 0) {
    return (
      <Center padding={8}>
        <Spinner size="lg" />
      </Center>
    );
  }
  return (
    <Problem
      title="Could not get the item"
      description={failed[0]?.error?.message}
      action={
        <Button
          label="Try again"
          onClick={() => failed.forEach((query) => void query.refetch())}
        />
      }
    />
  );
}

function ItemNotFound() {
  return (
    <Problem
      title="Item not found"
      description="It may have been deleted."
      action={<Button label="All items" href="/" />}
    />
  );
}

interface ProblemProps {
  title: string;
  description: string | undefined;
  action: ReactNode;
}

function Problem({ title, description, action }: ProblemProps) {
  const problem = useRef<HTMLDivElement>(null);
  useFocusIfLost(problem);

  return (
    <EmptyState
      ref={problem}
      tabIndex={-1}
      style={{ outline: 'none' }}
      headingLevel={1}
      title={title}
      description={description}
      actions={action}
    />
  );
}

interface ItemDetailsProps {
  item: Item;
  tags: Tag[];
  fields: FieldDefinition[];
}

function ItemDetails({ item, tags, fields }: ItemDetailsProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  useFocusIfLost(heading);

  return (
    <VStack padding={6} gap={4}>
      <HStack gap={3} vAlign="center" wrap="wrap">
        <Heading
          level={1}
          ref={heading}
          tabIndex={-1}
          style={{ outline: 'none', overflowWrap: 'anywhere' }}
        >
          {item.name}
        </Heading>
        {item.archived && <Token label="Archived" />}
      </HStack>
      <ItemActions item={item} />
      {item.description !== '' && (
        <Text style={{ whiteSpace: 'pre-line' }}>{item.description}</Text>
      )}
      <MetadataList>
        <MetadataListItem label="Quantity">
          <QuantityControl item={item} />
        </MetadataListItem>
        {item.location_id !== null && (
          <MetadataListItem label="Location">
            <LocationTrail id={item.location_id} />
          </MetadataListItem>
        )}
        {tags.length > 0 && (
          <MetadataListItem label="Tags">
            <Tokens labels={tags.map(({ name }) => name)} />
          </MetadataListItem>
        )}
        {shownFields(item.extra, fields).map(({ key, name, value }) => (
          <MetadataListItem key={key} label={name}>
            <FieldValue value={value} />
          </MetadataListItem>
        ))}
      </MetadataList>
    </VStack>
  );
}

/** The location after the ones that contain it, each leading to its items. */
function LocationTrail({ id }: { id: number }) {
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
          {location.name}
        </BreadcrumbItem>
      ))}
    </Breadcrumbs>
  );
}

function FieldValue({ value }: { value: ShownValue }) {
  switch (value.kind) {
    case 'text':
      return <Text style={{ whiteSpace: 'pre-line' }}>{value.text}</Text>;
    case 'link':
      return (
        <Link href={value.url} isExternalLink>
          {value.url}
        </Link>
      );
    case 'choices':
      return <Tokens labels={value.choices} />;
  }
}

function Tokens({ labels }: { labels: string[] }) {
  return (
    <HStack gap={1} wrap="wrap">
      {labels.map((label) => (
        <Token key={label} label={label} />
      ))}
    </HStack>
  );
}
