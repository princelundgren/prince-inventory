import type { FieldDefinition, Item, ItemPatch } from '../api/generated/model';
import {
  fieldChanges,
  fieldTexts,
  readSafeInteger,
  wholeNumberProblem,
  type FieldTexts,
} from '../fields/field-form';

/** What the controls of the item form hold. */
export interface ItemForm {
  name: string;
  description: string;
  quantity: string;
  /** The id of the location, or empty for none. */
  location: string;
  fields: FieldTexts;
}

export interface ItemFormChanges {
  patch: ItemPatch;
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
  fields: {},
};

export function itemForm(item: Item, definitions: FieldDefinition[]): ItemForm {
  return {
    name: item.name,
    description: item.description,
    quantity: String(item.quantity),
    location: String(item.location_id ?? ''),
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
  return { patch, quantityProblem, fieldProblems: problems };
}

export function hasChanges({ patch, quantityProblem, fieldProblems }: ItemFormChanges): boolean {
  return Object.keys(patch).length > 0 || quantityProblem !== undefined || fieldProblems.size > 0;
}
