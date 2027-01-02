import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Tokenizer } from '@astryxdesign/core/Tokenizer';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useMemo, useState } from 'react';
import { useParams, useSearchParams } from 'react-router';
import { createItem, patchItem } from '../api/generated/client';
import type { FieldDefinition, Item, ItemPatch, LocationNode, Tag } from '../api/generated/model';
import { hasCode } from '../api/request';
import { newRecordTexts } from '../fields/field-form';
import { FieldControls, usePendingTexts, useRefusedDates } from '../fields/FieldControls';
import { fieldLabel } from '../fields/field-values';
import { itemFieldsQuery } from '../fields/fields-query';
import { inLocation, listAddress, readWholeNumber } from '../items/item-filter';
import { EMPTY_ITEM, hasChanges, itemChanges, itemForm, type ItemForm } from '../items/item-form';
import { itemQuery, itemTagsQuery } from '../items/item-query';
import { savePictures } from '../items/item-picture';
import { keepTagsWhileErasing } from '../items/ItemTags';
import { locationPath, locationsQuery } from '../locations/locations-query';
import { LocationSelector } from '../locations/LocationSelector';
import { PictureField } from '../pictures/PictureField';
import { picturesChanged, savedPictures } from '../pictures/picture-order';
import { resolveTags } from '../tags/save-tags';
import { tagOption, tagSource, type TagOption } from '../tags/tag-options';
import { tagsQuery } from '../tags/tags-query';
import { errorStatus } from './error-status';
import { isCurrent, useFirst } from './form-data';
import { FormPage } from './FormPage';
import { ItemNotFound, NotLoaded } from './missing-data';

/** Makes an item, in the location that the address names, if any. */
export function NewItemPage() {
  const [params] = useSearchParams();
  const fields = useQuery(itemFieldsQuery);
  const tree = useQuery(locationsQuery);
  const tags = useQuery(tagsQuery);

  const start = useFirst(
    isCurrent(fields) && isCurrent(tree) && isCurrent(tags)
      ? { fields: fields.data, tree: tree.data, tags: tags.data }
      : undefined,
  );

  if (start === undefined) {
    return <NotLoaded title="Could not get the form" queries={[fields, tree, tags]} />;
  }
  const location = readWholeNumber(params.get('location') ?? '');
  const isKnown = location !== undefined && locationPath(start.tree, location).length > 0;
  return (
    <ItemFields
      opened={{
        ...EMPTY_ITEM,
        quantity: '1',
        location: isKnown ? String(location) : '',
        fields: newRecordTexts(start.fields),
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
  const itemTags = useQuery(itemTagsQuery(id));
  const fields = useQuery(itemFieldsQuery);
  const tree = useQuery(locationsQuery);
  const allTags = useQuery(tagsQuery);
  const start = useFirst(
    isCurrent(item) &&
      isCurrent(itemTags) &&
      isCurrent(fields) &&
      isCurrent(tree) &&
      isCurrent(allTags)
      ? {
          item: item.data,
          itemTags: itemTags.data,
          fields: fields.data,
          tree: tree.data,
          tags: allTags.data,
        }
      : undefined,
  );

  if (start !== undefined) {
    return (
      <ItemFields
        item={start.item}
        opened={itemForm(start.item, start.fields, start.itemTags)}
        fields={start.fields}
        tree={start.tree}
        tags={start.tags}
      />
    );
  }
  if (hasCode(item.error, 'not_found') || hasCode(itemTags.error, 'not_found')) {
    return <ItemNotFound />;
  }
  return (
    <NotLoaded title="Could not get the item" queries={[item, itemTags, fields, tree, allTags]} />
  );
}

interface ItemFieldsProps {
  /** The item to change, or nothing for a new one. */
  item?: Item;
  /** What the form starts with. Later values are ignored. */
  opened: ItemForm;
  fields: FieldDefinition[];
  tree: LocationNode[];
  tags: Tag[];
}

function ItemFields({ item, opened: firstOpened, fields, tree, tags }: ItemFieldsProps) {
  const [opened] = useState(firstOpened);
  const [form, setForm] = useState(opened);
  const [knownTags, setKnownTags] = useState(tags);
  const [openedIds] = useState(() => item?.image_ids ?? []);
  const [pictures, setPictures] = useState(() => savedPictures(openedIds));
  const hasPictureChanges = picturesChanged(pictures, openedIds);
  const { hasRefusedDate, onRefusedDate } = useRefusedDates();
  const { hasPendingText, onPendingText } = usePendingTexts();
  const [isChecked, setIsChecked] = useState(false);
  const queryClient = useQueryClient();
  const source = useMemo(() => tagSource(knownTags), [knownTags]);
  const change = (changed: Partial<ItemForm>) => setForm((form) => ({ ...form, ...changed }));
  const changes = itemChanges(item === undefined ? EMPTY_ITEM : opened, form, fields);
  const { patch, quantityProblem, fieldProblems } = changes;

  const onTagCreated = (option: TagOption, created: Tag) => {
    const replacement = tagOption(created);
    setKnownTags((prev) => (prev.some((tag) => tag.id === created.id) ? prev : [...prev, created]));
    queryClient.setQueryData(tagsQuery.queryKey, (prev) => {
      if (prev === undefined || prev.some((tag) => tag.id === created.id)) {
        return prev;
      }
      return [...prev, created].sort((a, b) =>
        a.name.toLowerCase().localeCompare(b.name.toLowerCase()),
      );
    });
    void queryClient.invalidateQueries({ queryKey: tagsQuery.queryKey });
    setForm((prev) => {
      const next: TagOption[] = [];
      const seen = new Set<string>();
      for (const current of prev.tags) {
        const mapped = current.id === option.id ? replacement : current;
        if (!seen.has(mapped.id)) {
          seen.add(mapped.id);
          next.push(mapped);
        }
      }
      return { ...prev, tags: next };
    });
  };

  return (
    <FormPage
      title={item === undefined ? 'New item' : `Edit ${item.name}`}
      hasChanges={
        hasChanges(itemChanges(opened, form, fields)) ||
        hasPictureChanges ||
        hasRefusedDate ||
        hasPendingText
      }
      check={() => {
        setIsChecked(true);
        return quantityProblem === undefined && fieldProblems.size === 0 && !hasRefusedDate;
      }}
      save={async () => {
        let nextPatch: ItemPatch = patch;
        let savedTags: Tag[] | undefined;
        if (changes.tagsChanged) {
          savedTags = await resolveTags(form.tags, onTagCreated);
          nextPatch = { ...nextPatch, tag_ids: savedTags.map((tag) => tag.id) };
        }
        const saved = await (item === undefined
          ? createItem({ ...nextPatch, name: form.name })
          : patchItem(item.id, nextPatch));
        queryClient.setQueryData(itemQuery(saved.id).queryKey, saved);
        if (savedTags !== undefined) {
          queryClient.setQueryData(itemTagsQuery(saved.id).queryKey, savedTags);
        } else if (item === undefined) {
          queryClient.setQueryData(itemTagsQuery(saved.id).queryKey, []);
        }
        // Untouched pictures are left alone, or a change made elsewhere would be undone.
        return !hasPictureChanges
          ? `/items/${saved.id}`
          : savePictures(saved, pictures, (updated) =>
              queryClient.setQueryData(itemQuery(updated.id).queryKey, updated),
            );
      }}
      cancelHref={item === undefined ? listOf(opened.location) : `/items/${item.id}`}
      labels={{
        name: 'Name',
        description: 'Description',
        quantity: 'Quantity',
        picture: 'Picture',
        tags: 'Tags',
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
          <PictureField
            item={item}
            itemName={form.name}
            picture={form.picture}
            onPictureChange={(picture) => change({ picture })}
            pictures={pictures}
            onPicturesChange={setPictures}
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
          <VStack width="100%" onKeyDownCapture={keepTagsWhileErasing}>
            <Tokenizer
              label="Tags"
              placeholder="Add a tag"
              width="100%"
              searchSource={source}
              value={form.tags}
              onChange={(tags) => change({ tags })}
              hasEntriesOnFocus
              hasCreate
              status={errorStatus(problemOf('tags'))}
            />
          </VStack>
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
