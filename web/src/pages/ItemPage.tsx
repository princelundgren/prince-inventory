import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { Token } from '@astryxdesign/core/Token';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useLocation, useParams } from 'react-router';
import type { Attachment, Comment, FieldDefinition, Item, Tag } from '../api/generated/model';
import { hasCode } from '../api/request';
import { CommentList } from '../comments/CommentList';
import { commentsQuery } from '../comments/comments-query';
import { shownFields } from '../fields/field-values';
import { FieldValue } from '../fields/FieldValue';
import { itemFieldsQuery } from '../fields/fields-query';
import { FileList } from '../files/FileList';
import { filesQuery } from '../files/files-query';
import { HeroPhoto } from '../files/HeroPhoto';
import { ItemActions } from '../items/ItemActions';
import { readWholeNumber } from '../items/item-filter';
import { photoFailure } from '../items/item-photo';
import { itemQuery, itemTagsQuery } from '../items/item-query';
import { ItemTags } from '../items/ItemTags';
import { PhotoRetry } from '../items/PhotoRetry';
import { QuantityControl } from '../items/QuantityControl';
import { LocationTrail } from '../locations/LocationTrail';
import { ItemDrawing } from '../pictures/ItemDrawing';
import { useDrawing } from '../pictures/use-drawing';
import { Description } from '../text/Description';
import { ItemNotFound, NotLoaded } from './missing-data';
import { RecordOverview, RecordPage } from './RecordPage';
import { RecordSkeleton } from './RecordSkeleton';

export function ItemPage() {
  const { id = '' } = useParams();
  const number = readWholeNumber(id);
  return number === undefined ? <ItemNotFound /> : <StoredItem key={number} id={number} />;
}

function StoredItem({ id }: { id: number }) {
  const item = useQuery(itemQuery(id));
  const tags = useQuery(itemTagsQuery(id));
  const fields = useQuery(itemFieldsQuery);
  const files = useQuery(filesQuery('item', id));
  const comments = useQuery(commentsQuery('item', id));

  if ([item, tags, files, comments].some(({ error }) => hasCode(error, 'not_found'))) {
    return <ItemNotFound />;
  }
  if (
    item.data !== undefined &&
    tags.data !== undefined &&
    fields.data !== undefined &&
    files.data !== undefined &&
    comments.data !== undefined
  ) {
    return (
      <ItemDetails
        item={item.data}
        tags={tags.data}
        fields={fields.data}
        files={files.data}
        comments={comments.data}
      />
    );
  }
  return (
    <NotLoaded
      title="Could not get the item"
      queries={[item, tags, fields, files, comments]}
      skeleton={<RecordSkeleton />}
    />
  );
}

interface ItemDetailsProps {
  item: Item;
  tags: Tag[];
  fields: FieldDefinition[];
  files: Attachment[];
  comments: Comment[];
}

function ItemDetails({ item, tags, fields, files, comments }: ItemDetailsProps) {
  const drawing = useDrawing(
    item.primary_image_id === null ? item.picture : null,
    item.primary_image_id === null ? item.name : undefined,
  );
  const failedPhoto = photoFailure(useLocation().state);
  // The history state outlives the failure.
  const [hasHadPhoto, setHasHadPhoto] = useState(false);
  if (!hasHadPhoto && item.primary_image_id !== null) {
    setHasHadPhoto(true);
  }
  return (
    <RecordPage
      hasOverview
      title={item.name}
      badge={item.archived && <Token label="Archived" />}
      place={item.location_id !== null && <LocationTrail id={item.location_id} />}
    >
      {failedPhoto !== undefined && !hasHadPhoto && (
        <PhotoRetry itemId={item.id} reason={failedPhoto} />
      )}
      <ItemActions item={item} />
      <RecordOverview
        photo={
          item.primary_image_id !== null ? (
            <HeroPhoto primaryImageId={item.primary_image_id} name={item.name} files={files} />
          ) : (
            (drawing.isPending || drawing.url !== undefined) && <ItemDrawing url={drawing.url} />
          )
        }
        description={item.description !== '' && <Description text={item.description} />}
        details={
          <MetadataList>
            <MetadataListItem label="Quantity">
              <QuantityControl item={item} />
            </MetadataListItem>
            <MetadataListItem label="Tags">
              <ItemTags itemId={item.id} tags={tags} />
            </MetadataListItem>
            {shownFields(item.extra, fields).map(({ key, name, value }) => (
              <MetadataListItem key={key} label={name}>
                <FieldValue value={value} />
              </MetadataListItem>
            ))}
          </MetadataList>
        }
      />
      <FileList entityType="item" id={item.id} files={files} />
      <CommentList entityType="item" id={item.id} comments={comments} />
    </RecordPage>
  );
}
