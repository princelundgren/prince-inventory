import type { FieldDefinition } from '../api/generated/model';
import { toggleSelection } from './facet-options';
import { filtersInUse } from './filter-sheet';
import type { ItemFilter } from './item-filter';

/** How the server names the filters that can be buttons. */
export const TAG_FILTER = 'tag';
export const ARCHIVED_FILTER = 'archived';
export const NAME_FILTER = 'name';
export const LOCATION_FILTER = 'location';
export const QUANTITY_FILTER = 'quantity';
export const CREATED_FILTER = 'created';
export const UPDATED_FILTER = 'updated';
export const fieldFilterId = (key: string) => `field:${key}`;

/** How many item fields are buttons until the person chooses, after Tag. */
const DEFAULT_FIELD_BUTTONS = 2;

/**
 * The filters that are buttons, in pin order. `stored` is the person's choice, `null` for the
 * default; fields that no longer exist are left out. Tag stays also while there are no tags.
 */
export function pinnedFilters(
  stored: readonly string[] | null,
  fields: readonly FieldDefinition[],
): string[] {
  const ids = fields.map(({ key }) => fieldFilterId(key));
  const known = new Set([
    TAG_FILTER,
    ARCHIVED_FILTER,
    NAME_FILTER,
    LOCATION_FILTER,
    QUANTITY_FILTER,
    CREATED_FILTER,
    UPDATED_FILTER,
    ...ids,
  ]);
  const chosen = stored ?? [TAG_FILTER, ...ids.slice(0, DEFAULT_FIELD_BUTTONS)];
  return chosen.filter((id) => known.has(id));
}

/** The whole list to store after `id` is pinned, which puts it last, or unpinned. */
export function togglePin(
  stored: readonly string[] | null,
  fields: readonly FieldDefinition[],
  id: string,
): string[] {
  return toggleSelection(pinnedFilters(stored, fields), id);
}

/** How many filters are in use that have no button to show it. */
export function filtersWithoutButton(filter: ItemFilter, pinned: readonly string[]): number {
  const buttons = new Set(pinned);
  const without = (entries: string[] | undefined) =>
    entries?.filter((raw) => !buttons.has(fieldFilterId(raw.split('=', 1)[0]!)));
  const unless = <T>(id: string, value: T) => (buttons.has(id) ? undefined : value);
  return filtersInUse({
    tag: buttons.has(TAG_FILTER) ? undefined : filter.tag,
    field: without(filter.field),
    field_min: without(filter.field_min),
    field_max: without(filter.field_max),
    archived: buttons.has(ARCHIVED_FILTER) ? undefined : filter.archived,
    name: unless(NAME_FILTER, filter.name),
    quantity_min: unless(QUANTITY_FILTER, filter.quantity_min),
    quantity_max: unless(QUANTITY_FILTER, filter.quantity_max),
    created_from: unless(CREATED_FILTER, filter.created_from),
    created_to: unless(CREATED_FILTER, filter.created_to),
    updated_from: unless(UPDATED_FILTER, filter.updated_from),
    updated_to: unless(UPDATED_FILTER, filter.updated_to),
  });
}
