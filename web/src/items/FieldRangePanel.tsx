import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { StackItem } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useMemo, useState, type ReactNode } from 'react';
import type { FieldDefinition } from '../api/generated/model';
import { scopedFieldValuesQuery } from '../fields/fields-query';
import { AppliedInput } from './AppliedInput';
import { DayInput } from './DayInput';
import { dedupeFieldValues, disjunctiveFilterParams, formatFacetValueLabel } from './facet-options';
import { fieldFilterValues, withFieldValues, type ItemFilter } from './item-filter';
import {
  dayNumber,
  fieldBounds,
  parseNumber,
  sliderScale,
  withDecimalPoint,
  withFieldBounds,
  type FieldBounds,
} from './number-range';
import { RangeSlider } from './RangeSlider';

interface FieldRangePanelProps {
  field: FieldDefinition;
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
  headerStart?: ReactNode;
}

/**
 * The filter of an integer, float or date field: typed bounds, a number applied on Enter or on
 * leaving the input, and a slider over the values the other filters leave, applied on release.
 * Exact values that the address already holds are listed, to be removed.
 */
export function FieldRangePanel({ field, filter, onChange, headerStart }: FieldRangePanelProps) {
  const isDate = field.field_type === 'date';
  const bounds = fieldBounds(filter, field.key);
  const exact = dedupeFieldValues(field, fieldFilterValues(filter, field.key));
  const params = useMemo(
    () => disjunctiveFilterParams(filter, { kind: 'field', key: field.key }),
    [filter, field.key],
  );
  const values = useQuery(scopedFieldValuesQuery(field.key, params));
  const scale = useMemo(
    () =>
      sliderScale(
        (values.data ?? []).map(({ value }) =>
          field.field_type === 'date' ? (dayNumber(value) ?? NaN) : Number(value),
        ),
        field.field_type,
      ),
    [values.data, field.field_type],
  );
  // Remounts the inputs, to drop text that was never applied.
  const [clearCount, setClearCount] = useState(0);
  // A decimal keypad may have no minus sign.
  const hasNegative = [...(values.data ?? []).map(({ value }) => value), bounds.min, bounds.max].some(
    (number) => Number(number) < 0,
  );
  const isActive = exact.length > 0 || bounds.min !== undefined || bounds.max !== undefined;
  const apply = (next: FieldBounds) => {
    if (next.min !== bounds.min || next.max !== bounds.max) {
      onChange(withFieldBounds(filter, field.key, next));
    }
  };

  return (
    <VStack gap={3}>
      {(headerStart !== undefined || isActive) && (
        <HStack hAlign="between" vAlign="center" gap={2}>
          {headerStart ?? <Text type="supporting">{field.name}</Text>}
          {isActive && (
            <Button
              size="sm"
              variant="ghost"
              label="Clear"
              // Keeps the focus in an input, whose blur would apply its text before the click.
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => {
                setClearCount(clearCount + 1);
                onChange(
                  withFieldBounds(withFieldValues(filter, field.key, []), field.key, {}),
                );
              }}
            />
          )}
        </HStack>
      )}
      {exact.length > 0 && (
        <HStack gap={1} vAlign="center" wrap="wrap">
          <Text type="supporting" color="secondary">
            Exactly
          </Text>
          {exact.map((value) => (
            <Token
              key={value}
              size="sm"
              label={formatFacetValueLabel(field, value)}
              onRemove={() =>
                onChange(
                  withFieldValues(
                    filter,
                    field.key,
                    exact.filter((other) => other !== value),
                  ),
                )
              }
            />
          ))}
        </HStack>
      )}
      {isDate ? (
        <>
          <DayInput label="From" day={bounds.min} onChange={(min) => apply({ ...bounds, min })} />
          <DayInput label="To" day={bounds.max} onChange={(max) => apply({ ...bounds, max })} />
        </>
      ) : (
        <HStack key={clearCount} gap={2} vAlign="start">
          <StackItem size="fill">
            <BoundInput
              label="Min"
              unit={field.unit}
              bound={bounds.min}
              hasNegative={hasNegative}
              onCommit={(min) => apply({ ...bounds, min })}
            />
          </StackItem>
          <StackItem size="fill">
            <BoundInput
              label="Max"
              unit={field.unit}
              bound={bounds.max}
              hasNegative={hasNegative}
              onCommit={(max) => apply({ ...bounds, max })}
            />
          </StackItem>
        </HStack>
      )}
      {/* Remounted by Clear, to drop a move a held key has yet to apply. */}
      <RangeSlider
        key={`slider-${clearCount}`}
        label={`${field.name} range`}
        query={values}
        scale={scale}
        bounds={bounds}
        format={(shown, position) =>
          isDate
            ? shown.textAt(position)
            : formatFacetValueLabel(field, String(shown.valueAt(position)))
        }
        onApply={apply}
      />
    </VStack>
  );
}

interface BoundInputProps {
  label: string;
  unit: string | null | undefined;
  bound: string | undefined;
  hasNegative: boolean;
  onCommit: (bound: string | undefined) => void;
}

function BoundInput({ label, unit, bound, hasNegative, onCommit }: BoundInputProps) {
  return (
    <AppliedInput
      label={unit ? `${label} (${unit})` : label}
      inputMode={hasNegative ? 'text' : 'decimal'}
      applied={bound}
      read={(typed) => {
        const text = withDecimalPoint(typed);
        return parseNumber(text) === undefined ? null : text;
      }}
      refusal="Not a number"
      onCommit={onCommit}
    />
  );
}
