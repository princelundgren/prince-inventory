import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams, useSearchParams } from 'react-router';
import { createItem, patchItem } from '../api/generated/client';
import type { FieldDefinition, Item, LocationNode } from '../api/generated/model';
import { hasCode } from '../api/request';
import { fieldTexts } from '../fields/field-form';
import { FieldControls, useRefusedDates } from '../fields/FieldControls';
import { fieldLabel } from '../fields/field-values';
import { itemFieldsQuery } from '../fields/fields-query';
import { inLocation, listAddress, readWholeNumber } from '../items/item-filter';
import { EMPTY_ITEM, hasChanges, itemChanges, itemForm, type ItemForm } from '../items/item-form';
import { itemQuery } from '../items/item-query';
import { locationPath, locationsQuery } from '../locations/locations-query';
import { LocationSelector } from '../locations/LocationSelector';
import { isCurrent, useFirst } from './form-data';
import { errorStatus } from './error-status';
import { FormPage } from './FormPage';
import { ItemNotFound, NotLoaded } from './missing-data';

/** Makes an item, in the location that the address names, if any. */
export function NewItemPage() {
  const [params] = useSearchParams();
  const fields = useQuery(itemFieldsQuery);
  const tree = useQuery(locationsQuery);

  const start = useFirst(
    isCurrent(fields) && isCurrent(tree) ? { fields: fields.data, tree: tree.data } : undefined,
  );

  if (start === undefined) {
    return <NotLoaded title="Could not get the form" queries={[fields, tree]} />;
  }
  const location = readWholeNumber(params.get('location') ?? '');
  const isKnown = location !== undefined && locationPath(start.tree, location).length > 0;
  return (
    <ItemFields
      opened={{
        ...EMPTY_ITEM,
        quantity: '1',
        location: isKnown ? String(location) : '',
        fields: fieldTexts({}, start.fields),
      }}
      {...start}
    />
  );
}

export function EditItemPage() {
  const { id = '' } = useParams();
  const number = readWholeNumber(id);
  return number === undefined ? <ItemNotFound /> : <StoredItemForm key={number} id={number} />;
}

function StoredItemForm({ id }: { id: number }) {
  const item = useQuery(itemQuery(id));
  const fields = useQuery(itemFieldsQuery);
  const tree = useQuery(locationsQuery);
  const start = useFirst(
    isCurrent(item) && isCurrent(fields) && isCurrent(tree)
      ? { item: item.data, fields: fields.data, tree: tree.data }
      : undefined,
  );

  if (start !== undefined) {
    return <ItemFields opened={itemForm(start.item, start.fields)} {...start} />;
  }
  if (hasCode(item.error, 'not_found')) {
    return <ItemNotFound />;
  }
  return <NotLoaded title="Could not get the item" queries={[item, fields, tree]} />;
}

interface ItemFieldsProps {
  /** The item to change, or nothing for a new one. */
  item?: Item;
  /** What the form starts with. Later values are ignored. */
  opened: ItemForm;
  fields: FieldDefinition[];
  tree: LocationNode[];
}

function ItemFields({ item, opened: firstOpened, fields, tree }: ItemFieldsProps) {
  const [opened] = useState(firstOpened);
  const [form, setForm] = useState(opened);
  const { hasRefusedDate, onRefusedDate } = useRefusedDates();
  const [isChecked, setIsChecked] = useState(false);
  const queryClient = useQueryClient();
  const change = (changed: Partial<ItemForm>) => setForm((form) => ({ ...form, ...changed }));
  const changes = itemChanges(item === undefined ? EMPTY_ITEM : opened, form, fields);
  const { patch, quantityProblem, fieldProblems } = changes;

  return (
    <FormPage
      title={item === undefined ? 'New item' : `Edit ${item.name}`}
      hasChanges={hasChanges(itemChanges(opened, form, fields)) || hasRefusedDate}
      check={() => {
        setIsChecked(true);
        return quantityProblem === undefined && fieldProblems.size === 0 && !hasRefusedDate;
      }}
      save={async () => {
        const saved = await (item === undefined
          ? createItem({ ...patch, name: form.name })
          : patchItem(item.id, patch));
        queryClient.setQueryData(itemQuery(saved.id).queryKey, saved);
        return `/items/${saved.id}`;
      }}
      cancelHref={item === undefined ? listOf(opened.location) : `/items/${item.id}`}
      labels={{
        name: 'Name',
        description: 'Description',
        quantity: 'Quantity',
        ...Object.fromEntries(fields.map((field) => [`extra.${field.key}`, fieldLabel(field)])),
      }}
    >
      {(problemOf) => (
        <>
          <TextInput
            label="Name"
            isRequired
            hasAutoFocus={item === undefined}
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
          <TextInput
            label="Quantity"
            isRequired
            inputMode="numeric"
            width="100%"
            value={form.quantity}
            onChange={(quantity) => change({ quantity })}
            status={errorStatus(
              (isChecked ? quantityProblem : undefined) ?? problemOf('quantity'),
            )}
          />
          <LocationSelector
            label="Location"
            tree={tree}
            value={form.location}
            onChange={(location) => change({ location })}
            placeholder="None"
          />
          <FieldControls
            definitions={fields}
            texts={form.fields}
            onChange={(key, text) =>
              setForm((form) => ({ ...form, fields: { ...form.fields, [key]: text } }))
            }
            onRefusedDate={onRefusedDate}
            problemOf={(key) =>
              (isChecked ? fieldProblems.get(key) : undefined) ?? problemOf(`extra.${key}`)
            }
            hasDefaults={item === undefined}
          />
        </>
      )}
    </FormPage>
  );
}

/** The list that leads to a new item in this location. */
function listOf(location: string): string {
  return listAddress(inLocation({}, location === '' ? undefined : Number(location)));
}
