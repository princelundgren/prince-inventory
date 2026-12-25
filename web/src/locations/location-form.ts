import type { FieldDefinition, Location, LocationPatch } from '../api/generated/model';
import { fieldChanges, fieldTexts, type FieldTexts } from '../fields/field-form';

/** What the controls of the location form hold. */
export interface LocationForm {
  name: string;
  description: string;
  /** The id of the location it is in, or empty for the top level. */
  parent: string;
  fields: FieldTexts;
}

export interface LocationFormChanges {
  patch: LocationPatch;
  /** What is wrong with a changed custom field, by key. */
  fieldProblems: Map<string, string>;
}

export const EMPTY_LOCATION: LocationForm = { name: '', description: '', parent: '', fields: {} };

export function locationForm(location: Location, definitions: FieldDefinition[]): LocationForm {
  return {
    name: location.name,
    description: location.description,
    parent: String(location.parent_id ?? ''),
    fields: fieldTexts(location.extra, definitions),
  };
}

/** The request that turns one into the other. It leaves out what was not changed. */
export function locationChanges(
  before: LocationForm,
  after: LocationForm,
  definitions: FieldDefinition[],
): LocationFormChanges {
  const patch: LocationPatch = {};
  if (after.name !== before.name) {
    patch.name = after.name;
  }
  if (after.description !== before.description) {
    patch.description = after.description;
  }
  if (after.parent !== before.parent) {
    patch.parent_id = after.parent === '' ? null : Number(after.parent);
  }
  const { values, problems } = fieldChanges(before.fields, after.fields, definitions);
  if (Object.keys(values).length > 0) {
    patch.extra = values;
  }
  return { patch, fieldProblems: problems };
}

export function hasChanges({ patch, fieldProblems }: LocationFormChanges): boolean {
  return Object.keys(patch).length > 0 || fieldProblems.size > 0;
}
