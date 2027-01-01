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
 * and a choice to show archived items. The search and the location are not among them.
 */
export function filtersInUse({ tag, field, field_min, field_max, archived }: ItemFilter): number {
  const keys = [...(field ?? []), ...(field_min ?? []), ...(field_max ?? [])].map(
    (raw) => raw.split('=', 1)[0],
  );
  const hasTags = (tag?.length ?? 0) > 0;
  const hasArchived = archived !== undefined && archived !== 'exclude';
  return new Set(keys).size + Number(hasTags) + Number(hasArchived);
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
    offset: undefined,
  };
}
