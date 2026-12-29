import type { SearchableItem, SearchSource } from '@astryxdesign/core/Typeahead';
import type { EntityType, FieldValueCount } from '../api/generated/model';

export const MAX_FIELD_VALUE_SUGGESTIONS = 10;

export interface FieldValueMeta {
  /** The stored or newly typed field value committed when chosen. */
  value: string;
  /** How many records currently store this value; omitted for a brand-new custom row. */
  count?: number;
  /** Whether this option commits a newly typed value rather than a stored suggestion. */
  isCustom?: boolean;
}

export type FieldValueOption = SearchableItem<FieldValueMeta>;

/** Whether a text value contains a line break and must render in a multi-line TextArea. */
export function hasLineBreak(text: string): boolean {
  return /[\r\n]/.test(text);
}

/**
 * Merges a pasted string containing an interior line break into the current input value at the
 * selection range, returning `undefined` for single-line text (including text with only leading or
 * trailing line breaks) so the browser handles it normally.
 */
export function insertMultilinePaste(
  current: string,
  pasted: string,
  selectionStart: number | null,
  selectionEnd: number | null,
): string | undefined {
  if (!hasLineBreak(pasted.trim())) {
    return undefined;
  }
  const start = selectionStart ?? current.length;
  const end = selectionEnd ?? current.length;
  return current.slice(0, start) + pasted + current.slice(end);
}

/** Wraps the current text value as the Typeahead's selected item, or null when empty. */
export function selectedFieldValueOption(text: string): FieldValueOption | null {
  return text === ''
    ? null
    : { id: valueOptionId(text), label: text, auxiliaryData: { value: text } };
}

/** Extracts the raw field text from a Typeahead selection. */
export function committedFieldValue(option: FieldValueOption | null): string {
  if (option === null) {
    return '';
  }
  return option.auxiliaryData?.value ?? option.label;
}

/** Supporting count text shown under a stored suggestion row. */
export function fieldValueCountLabel(count: number, entityType: EntityType): string {
  return `${count} ${count === 1 ? entityType : `${entityType}s`}`;
}

/**
 * Synchronous Typeahead source over previously stored values for a text custom field.
 *
 * - `bootstrap()` yields stored values in server order (most-used first).
 * - `search(query)` filters stored values case-insensitively, promotes exact matches so
 *   `maxMenuItems` never drops them, and includes a `"Use \"<typed>\""` row whenever the
 *   trimmed query does not exactly match an existing value.
 */
export function fieldValueSource(
  values: readonly FieldValueCount[],
  maxMenuItems = MAX_FIELD_VALUE_SUGGESTIONS,
): SearchSource<FieldValueOption> {
  const options: FieldValueOption[] = values.map(({ value, count }) => ({
    id: valueOptionId(value),
    label: value,
    auxiliaryData: { value, count },
  }));

  return {
    bootstrap: () => options,
    search: (query) => {
      const trimmed = query.trim();
      if (trimmed === '') {
        return [];
      }
      const needle = trimmed.toLowerCase();
      const matches = options
        .filter((option) => option.auxiliaryData!.value.toLowerCase().includes(needle))
        .sort((a, b) => matchRank(a, trimmed, needle) - matchRank(b, trimmed, needle));

      const hasExact = options.some((option) => option.auxiliaryData!.value === trimmed);
      if (hasExact) {
        return matches;
      }

      const custom: FieldValueOption = {
        id: `custom:${trimmed}`,
        label: `Use "${trimmed}"`,
        auxiliaryData: { value: trimmed, isCustom: true },
      };
      return [...matches.slice(0, Math.max(0, maxMenuItems - 1)), custom];
    },
  };
}

/**
 * Async Typeahead source that loads stored values on demand (when focused or searched) rather than
 * fetching every text field when a form mounts. Falls back to an empty list on load errors so
 * typing a new value still offers the `Use "…"` row.
 */
export function lazyFieldValueSource(
  load: () => Promise<readonly FieldValueCount[]>,
  maxMenuItems = MAX_FIELD_VALUE_SUGGESTIONS,
): SearchSource<FieldValueOption> {
  const read = () => load().catch(() => [] as readonly FieldValueCount[]);
  return {
    bootstrap: async () => fieldValueSource(await read(), maxMenuItems).bootstrap(),
    search: async (query) => {
      if (query.trim() === '') {
        return [];
      }
      return fieldValueSource(await read(), maxMenuItems).search(query);
    },
  };
}

function valueOptionId(value: string): string {
  return `value:${value}`;
}

function matchRank(option: FieldValueOption, exact: string, lower: string): number {
  const value = option.auxiliaryData!.value;
  if (value === exact) {
    return 0;
  }
  if (value.toLowerCase() === lower) {
    return 1;
  }
  return 2;
}
