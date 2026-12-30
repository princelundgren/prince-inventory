import {
  ListItemsArchived,
  ListItemsTagMode,
  type SearchItemsParams,
} from '../api/generated/model';

/** Maximum number of tag IDs or field filters the API accepts per request. */
export const MAX_FILTER_VALUES = 20;

/** What the item list shows. The address of the list holds it, under the names the API uses. */
export type ItemFilter = Partial<Omit<SearchItemsParams, 'limit'>>;

/** An address with a value that its parameter cannot have. */
export class FilterError extends Error {}

/** Throws `FilterError` instead of leaving out a value, which would show other items than asked for. */
export function readFilter(params: URLSearchParams): ItemFilter {
  return {
    q: readOne(params, 'q', readText)?.trim() || undefined,
    location: readOne(params, 'location', readWholeNumber),
    nested: readOne(params, 'nested', readBoolean),
    tag: readAll(params, 'tag', readWholeNumber),
    tag_mode: readOne(params, 'tag_mode', readTagMode),
    field: readAll(params, 'field', readText),
    field_min: readAll(params, 'field_min', readText),
    field_max: readAll(params, 'field_max', readText),
    archived: readOne(params, 'archived', readArchived),
    offset: readOne(params, 'offset', readWholeNumber) || undefined,
  };
}

/** Gives the error back instead of throwing it. */
export function tryReadFilter(params: URLSearchParams): ItemFilter | FilterError {
  try {
    return readFilter(params);
  } catch (error) {
    if (error instanceof FilterError) {
      return error;
    }
    throw error;
  }
}

/** The filter with another location, or none, from its first page. */
export function inLocation(filter: ItemFilter, location: number | undefined): ItemFilter {
  const nested = location === undefined ? undefined : true;
  return { ...filter, location, nested, offset: undefined };
}

/** The filter with the given tags selected (switching to OR when adding tags), from page 1. */
export function withTags(filter: ItemFilter, tags: readonly number[]): ItemFilter {
  const unique = [...new Set(tags)];
  const prevTags = filter.tag ?? [];
  const added = unique.some((id) => !prevTags.includes(id));
  return {
    ...filter,
    tag: unique.length > 0 ? unique : undefined,
    tag_mode: unique.length > 1 ? (added ? ListItemsTagMode.any : filter.tag_mode) : undefined,
    offset: undefined,
  };
}

/** Values currently selected for a custom field key in `filter.field`. */
export function fieldFilterValues(filter: ItemFilter, key: string): string[] {
  const prefix = `${key}=`;
  const values: string[] = [];
  for (const raw of filter.field ?? []) {
    if (raw.startsWith(prefix)) {
      const value = raw.slice(prefix.length);
      if (!values.includes(value)) {
        values.push(value);
      }
    }
  }
  return values;
}

/** The filter with the values for one custom field replaced, keeping other keys, from page 1. */
export function withFieldValues(
  filter: ItemFilter,
  key: string,
  values: readonly string[],
): ItemFilter {
  const prefix = `${key}=`;
  const others = (filter.field ?? []).filter((raw) => !raw.startsWith(prefix));
  const unique = [...new Set(values)];
  const next = [...others, ...unique.map((value) => `${key}=${value}`)];
  return {
    ...filter,
    field: next.length > 0 ? next : undefined,
    offset: undefined,
  };
}

/** The address of the list with this filter. An empty search and the first page are left out. */
export function listAddress(filter: ItemFilter): string {
  const params = new URLSearchParams();
  const { q, offset, ...others } = filter;
  const shown = { q: q?.trim() || undefined, ...others, offset: offset || undefined };
  for (const [name, value] of Object.entries(shown)) {
    for (const one of [value].flat()) {
      if (one !== undefined) {
        params.append(name, String(one));
      }
    }
  }
  return params.size === 0 ? '/' : `/?${params}`;
}

/** Reads a value, or gives `undefined` when the parameter cannot have it. */
type Read<T> = (value: string) => T | undefined;

const readText: Read<string> = (value) => value;

export const readWholeNumber: Read<number> = (value) => {
  const number = /^\d+$/.test(value) ? Number(value) : undefined;
  return Number.isSafeInteger(number) ? number : undefined;
};

const readBoolean: Read<boolean> = (value) =>
  value === 'true' ? true : value === 'false' ? false : undefined;

const readArchived: Read<ListItemsArchived> = (value) =>
  Object.values(ListItemsArchived).find((archived) => archived === value);

const readTagMode: Read<ListItemsTagMode> = (value) =>
  Object.values(ListItemsTagMode).find((mode) => mode === value);

function readAll<T>(params: URLSearchParams, name: string, read: Read<T>): T[] | undefined {
  const values = params.getAll(name).map((value) => {
    const result = read(value);
    if (result === undefined) {
      throw new FilterError(`The address has "${value}" for "${name}", which it cannot be.`);
    }
    return result;
  });
  return values.length === 0 ? undefined : values;
}

function readOne<T>(params: URLSearchParams, name: string, read: Read<T>): T | undefined {
  const values = readAll(params, name, read);
  if (values !== undefined && values.length > 1) {
    throw new FilterError(`The address has "${name}" more than once.`);
  }
  return values?.[0];
}
