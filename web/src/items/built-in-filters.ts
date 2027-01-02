import type { LocationOption } from '../locations/locations-query';
import { facetButtonSummary, type FacetButtonSummary } from './facet-options';
import {
  CREATED_FILTER,
  LOCATION_FILTER,
  NAME_FILTER,
  QUANTITY_FILTER,
  UPDATED_FILTER,
} from './filter-buttons';
import type { ItemFilter } from './item-filter';

/** The filters over what every item has, in the order they are listed. */
export const BUILT_IN_FILTERS = [
  { id: NAME_FILTER, name: 'Name' },
  { id: LOCATION_FILTER, name: 'Location' },
  { id: QUANTITY_FILTER, name: 'Quantity' },
  { id: CREATED_FILTER, name: 'Added' },
  { id: UPDATED_FILTER, name: 'Updated' },
] as const;

export type BuiltInFilterId = (typeof BUILT_IN_FILTERS)[number]['id'];

export function builtInFilter(id: string | null) {
  return BUILT_IN_FILTERS.find((one) => one.id === id);
}

/** What the filter has chosen, as shown beside its name; empty for nothing. */
export function builtInChosen(
  id: BuiltInFilterId,
  filter: ItemFilter,
  locations: readonly LocationOption[],
): string {
  switch (id) {
    case NAME_FILTER:
      return filter.name ?? '';
    case LOCATION_FILTER:
      return locations.find((location) => location.id === filter.location)?.name ?? '';
    case QUANTITY_FILTER:
      return quantityRange(filter.quantity_min, filter.quantity_max);
    case CREATED_FILTER:
      return dayRange(filter.created_from, filter.created_to);
    case UPDATED_FILTER:
      return dayRange(filter.updated_from, filter.updated_to);
  }
}

/** A built-in filter's button. */
export function builtInSummary(
  id: BuiltInFilterId,
  filter: ItemFilter,
  locations: readonly LocationOption[],
): FacetButtonSummary {
  const chosen = builtInChosen(id, filter, locations);
  return facetButtonSummary(builtInFilter(id)!.name, chosen === '' ? [] : [chosen]);
}

function quantityRange(min: number | undefined, max: number | undefined): string {
  if (min === undefined) {
    return max === undefined ? '' : `≤ ${max}`;
  }
  if (max === undefined) {
    return `≥ ${min}`;
  }
  return min === max ? String(min) : `${min}–${max}`;
}

function dayRange(from: string | undefined, to: string | undefined): string {
  if (from === undefined) {
    return to === undefined ? '' : `up to ${to}`;
  }
  if (to === undefined) {
    return `from ${from}`;
  }
  return from === to ? from : `${from} – ${to}`;
}
