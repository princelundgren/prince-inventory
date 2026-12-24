import { ListItemsArchived, type SearchItemsParams } from '../api/generated/model';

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
    field: readAll(params, 'field', readText),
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
