import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import type { FieldDefinition, Item, Tag } from '../api/generated/model';
import { hasCode } from '../api/request';
import { shownFields } from '../fields/field-values';
import { FieldValue } from '../fields/FieldValue';
import { itemFieldsQuery } from '../fields/fields-query';
import { ItemActions } from '../items/ItemActions';
import { readWholeNumber } from '../items/item-filter';
import { itemQuery, itemTagsQuery } from '../items/item-query';
import { ItemTags } from '../items/ItemTags';
import { QuantityControl } from '../items/QuantityControl';
import { LocationTrail } from '../locations/LocationTrail';
import { ItemNotFound, NotLoaded } from './missing-data';
import { RecordPage } from './RecordPage';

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
  return <NotLoaded title="Could not get the item" queries={[item, tags, fields]} />;
}

interface ItemDetailsProps {
  item: Item;
  tags: Tag[];
  fields: FieldDefinition[];
}

function ItemDetails({ item, tags, fields }: ItemDetailsProps) {
  return (
    <RecordPage title={item.name} badge={item.archived && <Token label="Archived" />}>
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
        <MetadataListItem label="Tags">
          <ItemTags itemId={item.id} tags={tags} />
        </MetadataListItem>
        {shownFields(item.extra, fields).map(({ key, name, value }) => (
          <MetadataListItem key={key} label={name}>
            <FieldValue value={value} />
          </MetadataListItem>
        ))}
      </MetadataList>
    </RecordPage>
  );
}
