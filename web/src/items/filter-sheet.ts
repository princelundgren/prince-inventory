import type { ItemFilter } from './item-filter';

/** "1 item" or "36 items". */
export function itemCount(total: number): string {
  return total === 1 ? '1 item' : `${total} items`;
}

/** The text of the button that closes the filter sheet; `total` is `undefined` while unknown. */
export function showItemsLabel(total: number | undefined): string {
  return total === undefined ? 'Show items' : `Show ${itemCount(total)}`;
}

/**
 * How many filters narrow or widen the list: the tags together, each field with values or a range,
 * a choice to show archived items, the name, the quantity and each of the two dates. The search and
 * the location are not among them.
 */
export function filtersInUse(filter: ItemFilter): number {
  const { tag, field, field_min, field_max, archived } = filter;
  const keys = [...(field ?? []), ...(field_min ?? []), ...(field_max ?? [])].map(
    (raw) => raw.split('=', 1)[0],
  );
  const inUse = [
    (tag?.length ?? 0) > 0,
    archived !== undefined && archived !== 'exclude',
    filter.name !== undefined,
    filter.quantity_min !== undefined || filter.quantity_max !== undefined,
    filter.created_from !== undefined || filter.created_to !== undefined,
    filter.updated_from !== undefined || filter.updated_to !== undefined,
  ];
  return new Set(keys).size + inUse.filter(Boolean).length;
}

/** The filter with only its search and location left, from page 1. */
export function withoutFilters(filter: ItemFilter): ItemFilter {
  return {
    ...filter,
    tag: undefined,
    tag_mode: undefined,
    field: undefined,
    field_min: undefined,
    field_max: undefined,
    archived: undefined,
    name: undefined,
    quantity_min: undefined,
    quantity_max: undefined,
    created_from: undefined,
    created_to: undefined,
    updated_from: undefined,
    updated_to: undefined,
    offset: undefined,
  };
}
