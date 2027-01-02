import type { SearchItemsParams } from '../api/generated/model';
import type { ItemFilter } from './item-filter';

/**
 * The instant the local day `YYYY-MM-DD`, or one `addDays` after it, starts, as a timestamp;
 * `undefined` when there is no such day.
 */
export function dayStart(day: string, addDays = 0): string | undefined {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (match === null) {
    return undefined;
  }
  const [year, month, date] = match.slice(1).map(Number) as [number, number, number];
  const start = new Date(2000, 0, 1);
  // Unlike the constructor, takes years below 100 as they are.
  start.setFullYear(year, month - 1, date);
  if (start.getMonth() !== month - 1 || start.getDate() !== date) {
    return undefined;
  }
  if (addDays !== 0) {
    start.setDate(date + addDays);
    // Midnight does not exist on the day some zones spring forward, which leaves 01:00 behind.
    start.setHours(0, 0, 0, 0);
  }
  const instant = start.toISOString();
  // The API takes no year of more than four digits.
  return /^\d{4}-/.test(instant) ? instant : undefined;
}

/** The local day, `YYYY-MM-DD`, that the timestamp falls on. */
export function localDay(timestamp: string): string {
  const instant = new Date(timestamp);
  const two = (part: number) => String(part).padStart(2, '0');
  const year = String(instant.getFullYear()).padStart(4, '0');
  return `${year}-${two(instant.getMonth() + 1)}-${two(instant.getDate())}`;
}

/** The filter as the API takes it: whole local days as the timestamps they start and end at. */
export function apiFilter({
  created_from,
  created_to,
  updated_from,
  updated_to,
  ...others
}: ItemFilter): Omit<SearchItemsParams, 'q' | 'limit'> & { q?: string } {
  const start = (day: string | undefined) => (day === undefined ? undefined : dayStart(day));
  const end = (day: string | undefined) => (day === undefined ? undefined : dayStart(day, 1));
  const times = {
    created_from: start(created_from),
    created_before: end(created_to),
    updated_from: start(updated_from),
    updated_before: end(updated_to),
  };
  const given = Object.entries(times).filter(([, time]) => time !== undefined);
  return { ...others, ...Object.fromEntries(given) };
}
