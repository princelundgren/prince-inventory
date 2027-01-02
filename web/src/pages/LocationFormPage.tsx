import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useMemo, useState } from 'react';
import { useParams } from 'react-router';
import { createLocation, patchLocation } from '../api/generated/client';
import type { FieldDefinition, Location, LocationNode } from '../api/generated/model';
import { hasCode } from '../api/request';
import { newRecordTexts } from '../fields/field-form';
import { FieldControls, usePendingTexts, useRefusedDates } from '../fields/FieldControls';
import { fieldLabel } from '../fields/field-values';
import { locationFieldsQuery } from '../fields/fields-query';
import { readWholeNumber } from '../items/item-filter';
import {
  EMPTY_LOCATION,
  hasChanges,
  locationChanges,
  locationForm,
  type LocationForm,
} from '../locations/location-form';
import { locationQuery, locationsQuery, withoutLocation } from '../locations/locations-query';
import { LocationSelector } from '../locations/LocationSelector';
import { isCurrent, useFirst } from './form-data';
import { errorStatus } from './error-status';
import { FormPage } from './FormPage';
import { LocationNotFound, NotLoaded } from './missing-data';

export function NewLocationPage() {
  const fields = useQuery(locationFieldsQuery);
  const tree = useQuery(locationsQuery);
  const start = useFirst(
    isCurrent(fields) && isCurrent(tree) ? { fields: fields.data, tree: tree.data } : undefined,
  );

  if (start === undefined) {
    return <NotLoaded title="Could not get the form" queries={[fields, tree]} />;
  }
  const opened = { ...EMPTY_LOCATION, fields: newRecordTexts(start.fields) };
  return <LocationFields opened={opened} {...start} />;
}

export function EditLocationPage() {
  const { id = '' } = useParams();
  const number = readWholeNumber(id);
  return number === undefined ? (
    <LocationNotFound />
  ) : (
    <StoredLocationForm key={number} id={number} />
  );
}

function StoredLocationForm({ id }: { id: number }) {
  const location = useQuery(locationQuery(id));
  const fields = useQuery(locationFieldsQuery);
  const tree = useQuery(locationsQuery);
  const start = useFirst(
    isCurrent(location) && isCurrent(fields) && isCurrent(tree)
      ? { location: location.data, fields: fields.data, tree: tree.data }
      : undefined,
  );

  if (start !== undefined) {
    return <LocationFields opened={locationForm(start.location, start.fields)} {...start} />;
  }
  if (hasCode(location.error, 'not_found')) {
    return <LocationNotFound />;
  }
  return <NotLoaded title="Could not get the location" queries={[location, fields, tree]} />;
}

interface LocationFieldsProps {
  /** The location to change, or nothing for a new one. */
  location?: Location;
  /** What the form starts with. Later values are ignored. */
  opened: LocationForm;
  fields: FieldDefinition[];
  tree: LocationNode[];
}

function LocationFields({ location, opened: firstOpened, fields, tree }: LocationFieldsProps) {
  const [opened] = useState(firstOpened);
  const [form, setForm] = useState(opened);
  const { hasRefusedDate, onRefusedDate } = useRefusedDates();
  const { hasPendingText, onPendingText } = usePendingTexts();
  const [isChecked, setIsChecked] = useState(false);
  const containers = useMemo(() => withoutLocation(tree, location?.id), [tree, location?.id]);
  const queryClient = useQueryClient();
  const change = (changed: Partial<LocationForm>) => setForm((form) => ({ ...form, ...changed }));
  const edited = locationChanges(opened, form, fields);
  // A new location sends all that is filled in, also what the form opened with.
  const changes = location === undefined ? locationChanges(EMPTY_LOCATION, form, fields) : edited;
  const { patch, fieldProblems } = changes;

  return (
    <FormPage
      title={location === undefined ? 'New location' : `Edit ${location.name}`}
      hasChanges={hasChanges(edited) || hasRefusedDate || hasPendingText}
      check={() => {
        setIsChecked(true);
        return fieldProblems.size === 0 && !hasRefusedDate;
      }}
      save={async () => {
        const saved = await (location === undefined
          ? createLocation({ ...patch, name: form.name })
          : patchLocation(location.id, patch));
        queryClient.setQueryData(locationQuery(saved.id).queryKey, saved);
        return `/locations/${saved.id}`;
      }}
      cancelHref={location === undefined ? '/' : `/locations/${location.id}`}
      labels={{
        name: 'Name',
        description: 'Description',
        ...Object.fromEntries(fields.map((field) => [`extra.${field.key}`, fieldLabel(field)])),
      }}
    >
      {(problemOf) => (
        <>
          <TextInput
            label="Name"
            isRequired
            hasAutoFocus={location === undefined}
            width="100%"
            value={form.name}
            onChange={(name) => change({ name })}
            status={errorStatus(problemOf('name'))}
          />
          <TextArea
            label="Description"
            width="100%"
            value={form.description}
            onChange={(description) => change({ description })}
            status={errorStatus(problemOf('description'))}
          />
          <LocationSelector
            label="Inside"
            tree={containers}
            value={form.parent}
            onChange={(parent) => change({ parent })}
            placeholder="No other location"
          />
          <FieldControls
            definitions={fields}
            texts={form.fields}
            onChange={(key, text) =>
              setForm((form) => ({ ...form, fields: { ...form.fields, [key]: text } }))
            }
            onRefusedDate={onRefusedDate}
            onPendingText={onPendingText}
            problemOf={(key) =>
              (isChecked ? fieldProblems.get(key) : undefined) ?? problemOf(`extra.${key}`)
            }
            hasDefaults={location === undefined}
          />
        </>
      )}
    </FormPage>
  );
}
