import { HStack } from '@astryxdesign/core/HStack';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useLocation, useParams } from 'react-router';
import type { Attachment, Comment, FieldDefinition, Item, Tag } from '../api/generated/model';
import { hasCode } from '../api/request';
import { CommentList } from '../comments/CommentList';
import { commentsQuery } from '../comments/comments-query';
import { shownFields } from '../fields/field-values';
import { itemFieldsQuery } from '../fields/fields-query';
import { filesQuery } from '../files/files-query';
import { Gallery } from '../files/Gallery';
import { ItemActions } from '../items/ItemActions';
import { readWholeNumber } from '../items/item-filter';
import { pictureFailure, shownPicture } from '../items/item-picture';
import { itemQuery, itemTagsQuery } from '../items/item-query';
import { ItemTags } from '../items/ItemTags';
import { PictureRetry } from '../items/PictureRetry';
import { QuantityControl } from '../items/QuantityControl';
import { WhereCard } from '../locations/WhereCard';
import { useDrawing } from '../pictures/use-drawing';
import { Description } from '../text/Description';
import { ItemNotFound, NotLoaded } from './missing-data';
import { RecordFields } from './RecordFields';
import { RecordPage } from './RecordPage';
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
  const failure = pictureFailure(useLocation().state);
  // The history state outlives the failure.
  const [hasNewPicture, setHasNewPicture] = useState(false);
  if (!hasNewPicture && failure !== undefined && shownPicture(item) !== failure.shown) {
    setHasNewPicture(true);
  }
  return (
    <RecordPage
      title={item.name}
      badge={item.archived && <Token label="Archived" />}
      overview={{
        notice:
          failure !== undefined && !hasNewPicture && <PictureRetry item={item} failure={failure} />,
        gallery: (
          <Gallery
            entityType="item"
            id={item.id}
            name={item.name}
            files={files}
            imageIds={item.image_ids}
            drawing={item.primary_image_id === null ? drawing : undefined}
          />
        ),
        summary: (
          <>
            <HStack gap={3} vAlign="center">
              <Text color="secondary">Quantity</Text>
              <QuantityControl item={item} />
            </HStack>
            <ItemActions item={item} />
            {item.location_id !== null && <WhereCard locationId={item.location_id} />}
            {item.description !== '' && <Description text={item.description} />}
            <RecordFields values={shownFields(item.extra, fields)} />
            <ItemTags itemId={item.id} tags={tags} />
          </>
        ),
      }}
    >
      <CommentList entityType="item" id={item.id} comments={comments} />
    </RecordPage>
  );
}
