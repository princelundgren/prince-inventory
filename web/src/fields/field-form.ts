import type { FieldDefinition } from '../api/generated/model';

/** What the controls of custom fields hold, by key. An empty text or list means no value. */
export type FieldTexts = Record<string, string | string[]>;

export interface FieldChanges {
  /** The new value of every changed field, `null` for one that was emptied. */
  values: Record<string, unknown>;
  /** What is wrong with a changed field, by key. */
  problems: Map<string, string>;
}

const WHOLE_NUMBER = /^[+-]?\d+$/;
const NUMBER = /^[+-]?(\d+(\.\d*)?|\.\d+)(e[+-]?\d+)?$/i;

/** The default of a date field that means the day a record is created. */
export const TODAY = 'today';

/** The date where the browser is, as YYYY-MM-DD. */
export function localToday(now = new Date()): string {
  const two = (part: number) => String(part).padStart(2, '0');
  return `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
}

/** What the controls of a new record start with: today's date where that is the default. */
export function newRecordTexts(definitions: FieldDefinition[], now = new Date()): FieldTexts {
  const today = localToday(now);
  const dated = definitions.filter(
    ({ field_type, default_value }) => field_type === 'date' && default_value === TODAY,
  );
  return fieldTexts(Object.fromEntries(dated.map(({ key }) => [key, today])), definitions);
}

export function fieldTexts(extra: Record<string, unknown>, definitions: FieldDefinition[]): FieldTexts {
  return Object.fromEntries(
    definitions.map(({ key, multi_choice }) => {
      const value = Object.hasOwn(extra, key) ? extra[key] : undefined;
      return [key, multi_choice ? [value ?? []].flat().map(String) : String(value ?? '')];
    }),
  );
}

/**
 * Compares texts, not values, so a number too large for the browser is never sent back rounded
 * by a form that did not touch it.
 */
export function fieldChanges(
  before: FieldTexts,
  after: FieldTexts,
  definitions: FieldDefinition[],
): FieldChanges {
  const values = new Map<string, unknown>();
  const problems = new Map<string, string>();
  for (const definition of definitions) {
    const { key } = definition;
    const text = textOf(after, key);
    if (isSameText(text, textOf(before, key))) {
      continue;
    }
    const value = text.length === 0 ? null : readValue(text, definition);
    if (value === undefined) {
      problems.set(key, numberProblem(text, definition));
    } else {
      values.set(key, value);
    }
  }
  return { values: Object.fromEntries(values), problems };
}

/** Empty for a field that the texts leave out. */
export function textOf(texts: FieldTexts, key: string): string | string[] {
  return Object.hasOwn(texts, key) ? (texts[key] ?? '') : '';
}

function isSameText(one: string | string[], other: string | string[]): boolean {
  return one.length === 0 ? other.length === 0 : JSON.stringify(one) === JSON.stringify(other);
}

function isWholeNumber(text: string): boolean {
  return WHOLE_NUMBER.test(text.trim());
}

/** The number, or `undefined` for text that is not a whole number the browser holds exactly. */
export function readSafeInteger(text: string): number | undefined {
  const number = isWholeNumber(text) ? Number(text) : undefined;
  return Number.isSafeInteger(number) ? number : undefined;
}

export function wholeNumberProblem(text: string | string[]): string {
  return isWholeNumber(String(text))
    ? `Type a number from ${Number.MIN_SAFE_INTEGER} to ${Number.MAX_SAFE_INTEGER}.`
    : 'Type a whole number.';
}

function numberProblem(text: string | string[], { field_type }: FieldDefinition): string {
  return field_type === 'integer' || isWholeNumber(String(text))
    ? wholeNumberProblem(text)
    : 'Type a number, such as 1.5.';
}

function readValue(text: string | string[], { field_type }: FieldDefinition): unknown {
  if (typeof text !== 'string') {
    return text;
  }
  switch (field_type) {
    case 'boolean':
      return text === 'true';
    case 'integer':
      return readSafeInteger(text);
    case 'float':
      return readNumber(text);
    case 'url':
      return text.trim();
    case 'text':
    case 'date':
    case 'choice':
      return text;
  }
}

function readNumber(text: string): number | undefined {
  if (isWholeNumber(text)) {
    return readSafeInteger(text);
  }
  const number = NUMBER.test(text.trim()) ? Number(text) : undefined;
  return Number.isFinite(number) ? number : undefined;
}
