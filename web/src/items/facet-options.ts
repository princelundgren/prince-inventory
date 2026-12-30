import type {
  FieldDefinition,
  FieldValueCount,
  ListFieldValuesParams,
  ListItemsArchived,
  ListTagCountsParams,
  Tag,
  TagCount,
} from '../api/generated/model';
import type { ItemFilter } from './item-filter';

/** Maximum number of custom field filter buttons shown directly in the row. */
const MAX_VISIBLE_FIELD_BUTTONS = 5;

/** Number of most-used options displayed above the A–Z divider when more than 5 exist. */
const TOP_OPTIONS_LIMIT = 5;

const MAX_SINGLE_LABEL_CHARS = 24;

export interface FacetOption {
  value: string;
  label: string;
  count: number;
  /** The value as a number, for integer and float fields. */
  number?: number;
}

export interface OrganizedFacetOptions {
  /** Top 5 most-used options (non-empty only when search is empty and options.length > 5). */
  top: FacetOption[];
  /** Every option A–Z (numbers by value) when `top` is shown, otherwise the options by count. */
  all: FacetOption[];
}

export interface PartitionedFacetFields {
  visible: FieldDefinition[];
  more: FieldDefinition[];
}

export interface FacetButtonSummary {
  label: string;
  badgeCount?: number;
  isActive: boolean;
}

/**
 * Splits item custom fields into the visible row (preferring `text`, `choice`, and `boolean`
 * in their configured display order, up to `maxVisible`) and the remaining fields for
 * the "More filters" popover.
 */
export function partitionFacetFields(
  fields: readonly FieldDefinition[],
  maxVisible = MAX_VISIBLE_FIELD_BUTTONS,
): PartitionedFacetFields {
  const visible: FieldDefinition[] = [];
  const more: FieldDefinition[] = [];
  for (const field of fields) {
    if (isPrimaryFacetType(field) && visible.length < maxVisible) {
      visible.push(field);
    } else {
      more.push(field);
    }
  }
  return { visible, more };
}

function isPrimaryFacetType(field: FieldDefinition): boolean {
  return (
    field.field_type === 'text' ||
    field.field_type === 'choice' ||
    field.field_type === 'boolean'
  );
}

/**
 * Builds disjunctive facet query params from `filter` by keeping all other active constraints
 * (`q`, `location`, `nested`, `archived`, other facets) while excluding this facet's own
 * selection so sibling options retain accurate counts.
 */
export function disjunctiveFilterParams(
  filter: ItemFilter,
  exclude: { kind: 'tag' } | { kind: 'field'; key: string },
): ListFieldValuesParams & ListTagCountsParams {
  const params: ListFieldValuesParams & ListTagCountsParams = {};
  const q = filter.q?.trim();
  if (q) {
    params.q = q;
  }
  if (filter.archived !== undefined) {
    params.archived = filter.archived;
  }
  if (filter.location !== undefined) {
    params.location = filter.location;
  }
  if (filter.nested !== undefined) {
    params.nested = filter.nested;
  }
  if (exclude.kind === 'field') {
    const prefix = `${exclude.key}=`;
    const others = (entries: string[] | undefined) => {
      const kept = (entries ?? []).filter((raw) => !raw.startsWith(prefix));
      return kept.length > 0 ? kept : undefined;
    };
    if (filter.tag && filter.tag.length > 0) {
      params.tag = filter.tag;
      if (filter.tag_mode !== undefined) {
        params.tag_mode = filter.tag_mode;
      }
    }
    const fields = others(filter.field);
    if (fields) {
      params.field = fields;
    }
    const minimums = others(filter.field_min);
    if (minimums) {
      params.field_min = minimums;
    }
    const maximums = others(filter.field_max);
    if (maximums) {
      params.field_max = maximums;
    }
  } else {
    if (filter.field && filter.field.length > 0) {
      params.field = filter.field;
    }
    if (filter.field_min && filter.field_min.length > 0) {
      params.field_min = filter.field_min;
    }
    if (filter.field_max && filter.field_max.length > 0) {
      params.field_max = filter.field_max;
    }
  }
  return params;
}

/**
 * Builds facet options for tags from server counts plus any currently selected tag IDs
 * that currently have 0 matching items under the other filters.
 */
export function mergeTagFacetOptions(
  counts: readonly TagCount[],
  allTags: readonly Tag[],
  selectedIds: readonly number[],
): FacetOption[] {
  const byId = new Map<string, FacetOption>();
  for (const entry of counts) {
    const value = String(entry.id);
    byId.set(value, { value, label: entry.name, count: entry.count });
  }
  const tagById = new Map(allTags.map((tag) => [tag.id, tag]));
  for (const id of selectedIds) {
    const value = String(id);
    if (!byId.has(value)) {
      const tag = tagById.get(id);
      if (tag) {
        byId.set(value, { value, label: tag.name, count: 0 });
      }
    }
  }
  return [...byId.values()];
}

/**
 * Returns the canonical deduplication key for a field value, collapsing numerically equal
 * spellings (such as `2` and `2.0`) when the integer part fits in a JS safe integer.
 */
export function facetValueKey(field: FieldDefinition, value: string): string {
  const num = numericSortKey(field, value);
  // Beyond 2^53 different whole numbers can parse to the same one.
  return num !== undefined && Number.isSafeInteger(Math.trunc(num)) ? String(num) : value;
}

/**
 * Deduplicates selected values of one custom field by `facetValueKey` (keeping the last spelling
 * for each key), so numerically equal spellings such as `2` and `2.0` appear once and clear in a
 * single click.
 */
export function dedupeFieldValues(field: FieldDefinition, values: readonly string[]): string[] {
  return [...new Map(values.map((value) => [facetValueKey(field, value), value])).values()];
}

/**
 * Builds facet options for a custom field from server counts plus any currently selected
 * values that currently have 0 matching items under the other filters.
 */
export function mergeFieldFacetOptions(
  field: FieldDefinition,
  counts: readonly FieldValueCount[],
  selectedValues: readonly string[],
): FacetOption[] {
  const makeOption = (value: string, count: number): FacetOption => {
    const num = numericSortKey(field, value);
    return num === undefined
      ? { value, label: formatFacetValueLabel(field, value), count }
      : { value, label: formatFacetValueLabel(field, value), count, number: num };
  };
  const selectedByKey = new Map(
    selectedValues.map((value) => [facetValueKey(field, value), value]),
  );
  const byKey = new Map<string, FacetOption>();
  for (const entry of counts) {
    const key = facetValueKey(field, entry.value);
    const count = (byKey.get(key)?.count ?? 0) + entry.count;
    byKey.set(key, makeOption(selectedByKey.get(key) ?? entry.value, count));
  }
  for (const [key, value] of selectedByKey) {
    if (!byKey.has(key)) {
      byKey.set(key, makeOption(value, 0));
    }
  }
  return [...byKey.values()];
}

function numericSortKey(field: FieldDefinition, raw: string): number | undefined {
  if (field.field_type !== 'integer' && field.field_type !== 'float') {
    return undefined;
  }
  const trimmed = raw.trim();
  if (trimmed === '') {
    return undefined;
  }
  const parsed = Number(trimmed);
  return Number.isFinite(parsed) ? parsed : undefined;
}

/** Formats a raw custom field filter value for human display (e.g. booleans as Yes/No). */
export function formatFacetValueLabel(field: FieldDefinition, raw: string): string {
  if (field.field_type === 'boolean') {
    if (raw === 'true') {
      return 'Yes';
    }
    if (raw === 'false') {
      return 'No';
    }
  }
  return field.unit ? `${raw} ${field.unit}` : raw;
}

/**
 * Organizes facet options for a popover:
 * - When `searchQuery` is empty and there are more than 5 options:
 *   `top` holds the top 5 by `count DESC, A–Z` (numbers by value), and `all` holds every option
 *   A–Z (numbers by value).
 * - When `searchQuery` is empty and there are <= 5 options:
 *   `top` is empty and `all` holds all options by `count DESC, A–Z` (numbers by value, no duplication).
 * - When `searchQuery` is non-empty:
 *   `top` is empty and `all` holds matching options ranked by `count DESC, A–Z` (numbers by value).
 */
export function organizeFacetOptions(
  options: readonly FacetOption[],
  searchQuery: string,
): OrganizedFacetOptions {
  const needle = searchQuery.trim().toLowerCase();
  if (needle !== '') {
    const filtered = options
      .filter((option) => option.label.toLowerCase().includes(needle))
      .sort(byCountDescThenName);
    return { top: [], all: filtered };
  }
  if (options.length <= TOP_OPTIONS_LIMIT) {
    return { top: [], all: [...options].sort(byCountDescThenName) };
  }
  const top = [...options].sort(byCountDescThenName).slice(0, TOP_OPTIONS_LIMIT);
  const all = [...options].sort(byNameAsc);
  return { top, all };
}

/**
 * Caps the rendered option rows at `maxRows` while keeping any currently selected options above
 * the cut so they can still be unchecked individually.
 */
export function limitFacetRows(
  all: readonly FacetOption[],
  selected: ReadonlySet<string>,
  maxRows: number,
): { visible: FacetOption[]; hiddenCount: number } {
  if (all.length <= maxRows) {
    return { visible: [...all], hiddenCount: 0 };
  }
  let selectedCount = 0;
  for (const option of all) {
    if (selected.has(option.value)) {
      selectedCount += 1;
    }
  }
  let remainingUnselected = Math.max(0, maxRows - selectedCount);
  const visible: FacetOption[] = [];
  for (const option of all) {
    if (selected.has(option.value)) {
      visible.push(option);
    } else if (remainingUnselected > 0) {
      visible.push(option);
      remainingUnselected -= 1;
    }
  }
  return { visible, hiddenCount: all.length - visible.length };
}

/** Toggles `value` in `selected`, returning a new array preserving existing order. */
export function toggleSelection<T>(selected: readonly T[], value: T): T[] {
  return selected.includes(value)
    ? selected.filter((item) => item !== value)
    : [...selected, value];
}

/** Compact label, optional count badge, and active flag for a filter dropdown button. */
export function facetButtonSummary(
  name: string,
  selectedLabels: readonly string[],
): FacetButtonSummary {
  if (selectedLabels.length === 0) {
    return { label: name, isActive: false };
  }
  if (selectedLabels.length === 1) {
    const single = truncateLabel(selectedLabels[0]!);
    return { label: `${name}: ${single}`, isActive: true };
  }
  return { label: name, badgeCount: selectedLabels.length, isActive: true };
}

/** Label and active state for the Archived filter button. */
export function archivedButtonSummary(archived: ListItemsArchived | undefined): FacetButtonSummary {
  if (archived === 'include') {
    return { label: 'Archived: Included', isActive: true };
  }
  if (archived === 'only') {
    return { label: 'Archived: Only', isActive: true };
  }
  return { label: 'Archived', isActive: false };
}

function byCountDescThenName(a: FacetOption, b: FacetOption): number {
  return b.count - a.count || byNameAsc(a, b);
}

function byNameAsc(a: FacetOption, b: FacetOption): number {
  if (a.number !== undefined && b.number !== undefined && a.number !== b.number) {
    return a.number - b.number;
  }
  const cmp = a.label.localeCompare(b.label, undefined, { sensitivity: 'base', numeric: true });
  if (cmp !== 0) {
    return cmp;
  }
  return a.label === b.label ? 0 : a.label < b.label ? -1 : 1;
}

function truncateLabel(text: string): string {
  const chars = [...text];
  if (chars.length <= MAX_SINGLE_LABEL_CHARS) {
    return text;
  }
  return `${chars.slice(0, MAX_SINGLE_LABEL_CHARS - 1).join('')}…`;
}
