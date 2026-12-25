import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { Text } from '@astryxdesign/core/Text';
import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import type { FieldDefinition, Location } from '../api/generated/model';
import { hasCode } from '../api/request';
import { shownFields } from '../fields/field-values';
import { FieldValue } from '../fields/FieldValue';
import { locationFieldsQuery } from '../fields/fields-query';
import { inLocation, listAddress, readWholeNumber } from '../items/item-filter';
import { locationQuery } from '../locations/locations-query';
import { LocationTrail } from '../locations/LocationTrail';
import { LocationNotFound, NotLoaded } from './missing-data';
import { RecordPage } from './RecordPage';

export function LocationPage() {
  const { id = '' } = useParams();
  const number = readWholeNumber(id);
  return number === undefined ? <LocationNotFound /> : <StoredLocation key={number} id={number} />;
}

function StoredLocation({ id }: { id: number }) {
  const location = useQuery(locationQuery(id));
  const fields = useQuery(locationFieldsQuery);

  if (hasCode(location.error, 'not_found')) {
    return <LocationNotFound />;
  }
  if (location.data !== undefined && fields.data !== undefined) {
    return <LocationDetails location={location.data} fields={fields.data} />;
  }
  return <NotLoaded title="Could not get the location" queries={[location, fields]} />;
}

interface LocationDetailsProps {
  location: Location;
  fields: FieldDefinition[];
}

function LocationDetails({ location, fields }: LocationDetailsProps) {
  const shown = shownFields(location.extra, fields);

  return (
    <RecordPage title={location.name}>
      <HStack gap={2}>
        <Button label="Edit" href={`/locations/${location.id}/edit`} />
        <Button label="Show items" href={listAddress(inLocation({}, location.id))} />
      </HStack>
      {location.description !== '' && (
        <Text style={{ whiteSpace: 'pre-line' }}>{location.description}</Text>
      )}
      {(location.parent_id !== null || shown.length > 0) && (
        <MetadataList>
          {location.parent_id !== null && (
            <MetadataListItem label="Inside">
              <LocationTrail id={location.parent_id} />
            </MetadataListItem>
          )}
          {shown.map(({ key, name, value }) => (
            <MetadataListItem key={key} label={name}>
              <FieldValue value={value} />
            </MetadataListItem>
          ))}
        </MetadataList>
      )}
    </RecordPage>
  );
}
