import type { FieldDefinition, Item, ItemPatch, Tag } from '../api/generated/model';
import {
  fieldChanges,
  fieldTexts,
  readSafeInteger,
  wholeNumberProblem,
  type FieldTexts,
} from '../fields/field-form';
import { tagOption, tagsChanged, uniqueTagIds, type TagOption } from '../tags/tag-options';

/** What the controls of the item form hold. */
export interface ItemForm {
  name: string;
  description: string;
  quantity: string;
  /** The id of the location, or empty for none. */
  location: string;
  /** The id of a name in the picture library, or empty for none. */
  picture: string;
  tags: TagOption[];
  fields: FieldTexts;
}

export interface ItemFormChanges {
  patch: ItemPatch;
  tagsChanged: boolean;
  quantityProblem: string | undefined;
  /** What is wrong with a changed custom field, by key. */
  fieldProblems: Map<string, string>;
}

/** What a new item is compared with, so that all that is filled in is sent. */
export const EMPTY_ITEM: ItemForm = {
  name: '',
  description: '',
  quantity: '',
  location: '',
  picture: '',
  tags: [],
  fields: {},
};

export function itemForm(
  item: Item,
  definitions: FieldDefinition[],
  tags: Tag[] = [],
): ItemForm {
  return {
    name: item.name,
    description: item.description,
    quantity: String(item.quantity),
    location: String(item.location_id ?? ''),
    picture: item.picture ?? '',
    tags: tags.map(tagOption),
    fields: fieldTexts(item.extra, definitions),
  };
}

/** The request that turns one into the other. It leaves out what was not changed. */
export function itemChanges(
  before: ItemForm,
  after: ItemForm,
  definitions: FieldDefinition[],
): ItemFormChanges {
  const patch: ItemPatch = {};
  if (after.name !== before.name) {
    patch.name = after.name;
  }
  if (after.description !== before.description) {
    patch.description = after.description;
  }
  if (after.location !== before.location) {
    patch.location_id = after.location === '' ? null : Number(after.location);
  }
  if (after.picture !== before.picture) {
    patch.picture = after.picture === '' ? null : after.picture;
  }
  let quantityProblem: string | undefined;
  if (after.quantity !== before.quantity || after.quantity === '') {
    const quantity = readSafeInteger(after.quantity);
    if (quantity === undefined) {
      quantityProblem = wholeNumberProblem(after.quantity);
    } else {
      patch.quantity = quantity;
    }
  }
  const { values, problems } = fieldChanges(before.fields, after.fields, definitions);
  if (Object.keys(values).length > 0) {
    patch.extra = values;
  }
  const didTagsChange = tagsChanged(before.tags, after.tags);
  if (
    didTagsChange &&
    after.tags.every(({ auxiliaryData }) => auxiliaryData?.tagId !== undefined)
  ) {
    patch.tag_ids = uniqueTagIds(after.tags);
  }
  return { patch, tagsChanged: didTagsChange, quantityProblem, fieldProblems: problems };
}

export function hasChanges({
  patch,
  tagsChanged,
  quantityProblem,
  fieldProblems,
}: ItemFormChanges): boolean {
  return (
    Object.keys(patch).length > 0 ||
    tagsChanged ||
    quantityProblem !== undefined ||
    fieldProblems.size > 0
  );
}
