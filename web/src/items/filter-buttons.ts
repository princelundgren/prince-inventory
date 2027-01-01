import type { FieldDefinition } from '../api/generated/model';
import { toggleSelection } from './facet-options';
import { filtersInUse } from './filter-sheet';
import type { ItemFilter } from './item-filter';

/** How the server names the filters that can be buttons. */
export const TAG_FILTER = 'tag';
export const ARCHIVED_FILTER = 'archived';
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
  const known = new Set([TAG_FILTER, ARCHIVED_FILTER, ...ids]);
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
  return filtersInUse({
    tag: buttons.has(TAG_FILTER) ? undefined : filter.tag,
    field: without(filter.field),
    field_min: without(filter.field_min),
    field_max: without(filter.field_max),
    archived: buttons.has(ARCHIVED_FILTER) ? undefined : filter.archived,
  });
}
