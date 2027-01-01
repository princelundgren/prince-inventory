import type { FieldDefinition } from '../api/generated/model';
import type { FacetButtonSummary } from './facet-options';
import type { ItemFilter } from './item-filter';

/** The bounds of one number field, as the text the address holds. */
export interface FieldBounds {
  min?: string;
  max?: string;
}

export type BoundSide = keyof FieldBounds;

const PARAMETERS = { min: 'field_min', max: 'field_max' } as const;

export function isNumberField(field: FieldDefinition): boolean {
  return field.field_type === 'integer' || field.field_type === 'float';
}

/** The finite number that `text` writes in decimal notation, which the API reads as a bound too. */
export function parseNumber(text: string): number | undefined {
  if (!/^[+-]?(\d+(\.\d*)?|\.\d+)([eE][+-]?\d+)?$/.test(text)) {
    return undefined;
  }
  const number = Number(text);
  return Number.isFinite(number) ? number : undefined;
}

/**
 * Typed text with a decimal comma, which some phone keypads have in place of a point, turned into a
 * point. Three digits after the comma are left alone, since "1,000" may mean a thousand.
 */
export function withDecimalPoint(text: string): string {
  return text.replace(/^([+-]?\d*),(?!\d{3}$)(\d+)$/, '$1.$2');
}

/** The bounds that decide what matches: the highest minimum and the lowest maximum of the field. */
export function fieldBounds(filter: ItemFilter, key: string): FieldBounds {
  const strictest = (side: BoundSide): string | undefined => {
    const prefix = `${key}=`;
    const sign = side === 'min' ? 1 : -1;
    return (filter[PARAMETERS[side]] ?? [])
      .filter((raw) => raw.startsWith(prefix))
      .flatMap((raw) => {
        const text = raw.slice(prefix.length);
        const value = parseNumber(text);
        return value === undefined ? [] : [{ text, value }];
      })
      .sort((a, b) => sign * (b.value - a.value))[0]?.text;
  };
  return { min: strictest('min'), max: strictest('max') };
}

/** The filter with both bounds of one field replaced, keeping other fields, from page 1. */
export function withFieldBounds(filter: ItemFilter, key: string, bounds: FieldBounds): ItemFilter {
  const prefix = `${key}=`;
  const replaced = (side: BoundSide): string[] | undefined => {
    const next = (filter[PARAMETERS[side]] ?? []).filter((raw) => !raw.startsWith(prefix));
    const bound = bounds[side];
    if (bound !== undefined) {
      next.push(prefix + bound);
    }
    return next.length > 0 ? next : undefined;
  };
  return { ...filter, field_min: replaced('min'), field_max: replaced('max'), offset: undefined };
}

/** The filter without the bounds the API would refuse: of a field that is gone or holds no numbers. */
export function withKnownBounds(
  filter: ItemFilter,
  fields: readonly FieldDefinition[],
): ItemFilter {
  const numbers = new Set(fields.filter(isNumberField).map(({ key }) => key));
  const known = (bounds: string[] | undefined): string[] | undefined => {
    const kept = (bounds ?? []).filter((raw) => {
      const end = raw.indexOf('=');
      return end > 0 && numbers.has(raw.slice(0, end)) && parseNumber(raw.slice(end + 1)) !== undefined;
    });
    return kept.length > 0 ? kept : undefined;
  };
  return { ...filter, field_min: known(filter.field_min), field_max: known(filter.field_max) };
}

/** The chosen range, if any, and the exact values of a number field, without the unit. */
export function numberFieldChoices(
  exact: readonly string[],
  { min, max }: FieldBounds,
): string[] {
  const range =
    min !== undefined && max !== undefined
      ? `${min}–${max}`
      : min !== undefined
        ? `from ${min}`
        : max !== undefined
          ? `up to ${max}`
          : undefined;
  return range === undefined ? [...exact] : [range, ...exact];
}

/** A number field's button: its range and exact values, with the unit. */
export function numberFieldSummary(
  { name, unit }: FieldDefinition,
  exact: readonly string[],
  bounds: FieldBounds,
): FacetButtonSummary {
  const chosen = numberFieldChoices(exact, bounds);
  if (chosen.length === 0) {
    return { label: name, isActive: false };
  }
  if (chosen.length === 1) {
    return { label: `${name}: ${chosen[0]}${unit ? ` ${unit}` : ''}`, isActive: true };
  }
  return { label: name, badgeCount: chosen.length, isActive: true };
}

/**
 * A slider over the values of a field, in whole positions so that dragging cannot add rounding
 * errors. The first and last positions stand for the lowest and highest value themselves.
 */
export interface SliderScale {
  first: number;
  last: number;
  valueAt: (position: number) => number;
  positionOf: (value: number) => number;
}

/** `undefined` with fewer than two distinct values, which leave nothing to slide between. */
export function sliderScale(
  values: readonly number[],
  fieldType: FieldDefinition['field_type'],
): SliderScale | undefined {
  const finite = values.filter(Number.isFinite);
  const low = finite.reduce((a, b) => Math.min(a, b), Infinity);
  const high = finite.reduce((a, b) => Math.max(a, b), -Infinity);
  if (!(low < high)) {
    return undefined;
  }
  // A float steps by the power of ten that gives at least 100 positions.
  const exponent = fieldType === 'integer' ? 0 : Math.floor(Math.log10((high - low) / 100));
  const factor = 10 ** Math.abs(exponent);
  // Dividing by a whole power of ten gives 12.3, where multiplying by 0.1 would not.
  const toPosition = (value: number) => (exponent < 0 ? value * factor : value / factor);
  const toValue = (position: number) => (exponent < 0 ? position / factor : position * factor);
  let first = Math.floor(toPosition(low));
  let last = Math.ceil(toPosition(high));
  // Binary rounding can move an end by a whole step, as in 0.29 * 100.
  if (toValue(first + 1) <= low) {
    first += 1;
  }
  if (toValue(last - 1) >= high) {
    last -= 1;
  }
  if (!Number.isSafeInteger(first) || !Number.isSafeInteger(last) || !(first < last)) {
    return undefined;
  }
  return {
    first,
    last,
    valueAt: (position) => (position <= first ? low : position >= last ? high : toValue(position)),
    positionOf: (value) =>
      value <= low
        ? first
        : value >= high
          ? last
          : Math.min(last, Math.max(first, Math.round(toPosition(value)))),
  };
}

/** Where the two thumbs stand for these bounds; a side without one is at its end. */
export function thumbPositions(scale: SliderScale, { min, max }: FieldBounds): [number, number] {
  const at = (bound: string | undefined, end: number) => {
    const number = bound === undefined ? undefined : parseNumber(bound);
    return number === undefined ? end : scale.positionOf(number);
  };
  const lower = at(min, scale.first);
  return [lower, Math.max(lower, at(max, scale.last))];
}

/**
 * The bounds after the thumbs moved. A side whose thumb stayed keeps its bound, which may be
 * outside the slider or between two positions. A thumb at its end means no bound.
 */
export function boundsFromThumbs(
  scale: SliderScale,
  current: FieldBounds,
  [lower, upper]: readonly [number, number],
): FieldBounds {
  const [wasLower, wasUpper] = thumbPositions(scale, current);
  return {
    min:
      lower === wasLower
        ? current.min
        : lower <= scale.first
          ? undefined
          : String(scale.valueAt(lower)),
    max:
      upper === wasUpper
        ? current.max
        : upper >= scale.last
          ? undefined
          : String(scale.valueAt(upper)),
  };
}
