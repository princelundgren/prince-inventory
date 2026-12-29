import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import type { Attachment, Comment, FieldDefinition, Location } from '../api/generated/model';
import { hasCode } from '../api/request';
import { CommentList } from '../comments/CommentList';
import { commentsQuery } from '../comments/comments-query';
import { shownFields } from '../fields/field-values';
import { FieldValue } from '../fields/FieldValue';
import { locationFieldsQuery } from '../fields/fields-query';
import { FileList } from '../files/FileList';
import { filesQuery } from '../files/files-query';
import { HeroPhoto } from '../files/HeroPhoto';
import { readWholeNumber } from '../items/item-filter';
import { LocationActions } from '../locations/LocationActions';
import { locationQuery } from '../locations/locations-query';
import { LocationTrail } from '../locations/LocationTrail';
import { Description } from '../text/Description';
import { LocationNotFound, NotLoaded } from './missing-data';
import { RecordOverview, RecordPage } from './RecordPage';
import { RecordSkeleton } from './RecordSkeleton';

export function LocationPage() {
  const { id = '' } = useParams();
  const number = readWholeNumber(id);
  return number === undefined ? <LocationNotFound /> : <StoredLocation key={number} id={number} />;
}

function StoredLocation({ id }: { id: number }) {
  const location = useQuery(locationQuery(id));
  const fields = useQuery(locationFieldsQuery);
  const files = useQuery(filesQuery('location', id));
  const comments = useQuery(commentsQuery('location', id));

  if ([location, files, comments].some(({ error }) => hasCode(error, 'not_found'))) {
    return <LocationNotFound />;
  }
  if (
    location.data !== undefined &&
    fields.data !== undefined &&
    files.data !== undefined &&
    comments.data !== undefined
  ) {
    return (
      <LocationDetails
        location={location.data}
        fields={fields.data}
        files={files.data}
        comments={comments.data}
      />
    );
  }
  return (
    <NotLoaded
      title="Could not get the location"
      queries={[location, fields, files, comments]}
      skeleton={<RecordSkeleton />}
    />
  );
}

interface LocationDetailsProps {
  location: Location;
  fields: FieldDefinition[];
  files: Attachment[];
  comments: Comment[];
}

function LocationDetails({ location, fields, files, comments }: LocationDetailsProps) {
  const shown = shownFields(location.extra, fields);

  return (
    <RecordPage
      hasOverview
      title={location.name}
      place={location.parent_id !== null && <LocationTrail id={location.parent_id} />}
    >
      <LocationActions location={location} />
      <RecordOverview
        photo={
          location.primary_image_id !== null && (
            <HeroPhoto
              primaryImageId={location.primary_image_id}
              name={location.name}
              files={files}
            />
          )
        }
        description={
          location.description !== '' && <Description text={location.description} />
        }
        details={
          shown.length > 0 && (
            <MetadataList>
              {shown.map(({ key, name, value }) => (
                <MetadataListItem key={key} label={name}>
                  <FieldValue value={value} />
                </MetadataListItem>
              ))}
            </MetadataList>
          )
        }
      />
      <FileList entityType="location" id={location.id} files={files} />
      <CommentList entityType="location" id={location.id} comments={comments} />
    </RecordPage>
  );
}
