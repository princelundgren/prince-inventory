import { Selector } from '@astryxdesign/core/Selector';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useQuery, useQueryClient, type UseQueryResult } from '@tanstack/react-query';
import { useMemo, useState } from 'react';
import { useParams, useSearchParams } from 'react-router';
import { createItem, patchItem } from '../api/generated/client';
import type { FieldDefinition, Item, LocationNode } from '../api/generated/model';
import { hasCode } from '../api/request';
import { fieldTexts, textOf } from '../fields/field-form';
import { FieldControl } from '../fields/FieldControl';
import { itemFieldsQuery } from '../fields/fields-query';
import { inLocation, listAddress, readWholeNumber } from '../items/item-filter';
import { EMPTY_ITEM, hasChanges, itemChanges, itemForm, type ItemForm } from '../items/item-form';
import { itemQuery } from '../items/item-query';
import { locationOptions, locationPath, locationsQuery } from '../locations/locations-query';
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

/** Whether this is what the server has now, not what the app read for an earlier page. */
function isCurrent<Data>(query: UseQueryResult<Data>): query is UseQueryResult<Data> & { data: Data } {
  return query.isSuccess && query.isFetchedAfterMount;
}

/** The first value there is. A form keeps it, so that reading data again changes nothing in it. */
function useFirst<Value>(value: Value | undefined): Value | undefined {
  const [first, setFirst] = useState(value);
  if (first === undefined && value !== undefined) {
    setFirst(value);
  }
  return first;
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
  const [refusedDates, setRefusedDates] = useState<ReadonlySet<string>>(new Set());
  const [isChecked, setIsChecked] = useState(false);
  const locations = useMemo(
    () => locationOptions(tree).map(({ id, path }) => ({ value: String(id), label: path })),
    [tree],
  );
  const queryClient = useQueryClient();
  const change = (changed: Partial<ItemForm>) => setForm((form) => ({ ...form, ...changed }));
  const changes = itemChanges(item === undefined ? EMPTY_ITEM : opened, form, fields);
  const { patch, quantityProblem, fieldProblems } = changes;

  return (
    <FormPage
      title={item === undefined ? 'New item' : `Edit ${item.name}`}
      hasChanges={hasChanges(itemChanges(opened, form, fields)) || refusedDates.size > 0}
      check={() => {
        setIsChecked(true);
        const problems = fieldProblems.size + refusedDates.size;
        return quantityProblem === undefined && problems === 0;
      }}
      save={async () => {
        const saved = await (item === undefined
          ? createItem({ ...patch, name: form.name })
          : patchItem(item.id, patch));
        queryClient.setQueryData(itemQuery(saved.id).queryKey, saved);
        return `/items/${saved.id}`;
      }}
      cancelHref={item === undefined ? listOf(opened.location) : `/items/${item.id}`}
    >
      <TextInput
        label="Name"
        isRequired
        hasAutoFocus={item === undefined}
        width="100%"
        value={form.name}
        onChange={(name) => change({ name })}
      />
      <TextArea
        label="Description"
        width="100%"
        value={form.description}
        onChange={(description) => change({ description })}
      />
      <TextInput
        label="Quantity"
        isRequired
        inputMode="numeric"
        width="100%"
        value={form.quantity}
        onChange={(quantity) => change({ quantity })}
        status={
          isChecked && quantityProblem !== undefined
            ? { type: 'error', message: quantityProblem }
            : undefined
        }
      />
      <Selector
        label="Location"
        options={locations}
        placeholder="None"
        hasSearch
        hasClear
        width="100%"
        value={form.location === '' ? null : form.location}
        onChange={(location) => change({ location: location ?? '' })}
      />
      {fields.map((definition) => {
        const { key } = definition;
        return (
          <FieldControl
            key={key}
            definition={definition}
            text={textOf(form.fields, key)}
            onChange={(text) =>
              setForm((form) => ({ ...form, fields: { ...form.fields, [key]: text } }))
            }
            onRefusedDate={(isRefused) => setRefusedDates((dates) => withKey(dates, key, isRefused))}
            problem={isChecked ? fieldProblems.get(key) : undefined}
            hasDefaults={item === undefined}
          />
        );
      })}
    </FormPage>
  );
}

/** The list that leads to a new item in this location. */
function listOf(location: string): string {
  return listAddress(inLocation({}, location === '' ? undefined : Number(location)));
}

function withKey(keys: ReadonlySet<string>, key: string, isIn: boolean): ReadonlySet<string> {
  const others = [...keys].filter((other) => other !== key);
  return new Set(isIn ? [...others, key] : others);
}
