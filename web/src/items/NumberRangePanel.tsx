import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Slider } from '@astryxdesign/core/Slider';
import { Spinner } from '@astryxdesign/core/Spinner';
import { StackItem } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { Token } from '@astryxdesign/core/Token';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useMemo, useRef, useState, type ReactNode } from 'react';
import type { FieldDefinition } from '../api/generated/model';
import { scopedFieldValuesQuery } from '../fields/fields-query';
import { dedupeFieldValues, disjunctiveFilterParams, formatFacetValueLabel } from './facet-options';
import { fieldFilterValues, withFieldValues, type ItemFilter } from './item-filter';
import {
  boundsFromThumbs,
  fieldBounds,
  parseNumber,
  sliderScale,
  thumbPositions,
  withDecimalPoint,
  withFieldBounds,
  type FieldBounds,
  type SliderScale,
} from './number-range';

/** Keys that move a slider thumb, which repeat while held. */
const SLIDER_KEYS = /^(Arrow|Page|Home$|End$)/;

interface NumberRangePanelProps {
  field: FieldDefinition;
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
  headerStart?: ReactNode;
}

/**
 * The filter of an integer or float field: typed bounds, applied on Enter or on leaving the input,
 * and a slider over the values the other filters leave, applied on release. Exact values that the
 * address already holds are listed, to be removed.
 */
export function NumberRangePanel({ field, filter, onChange, headerStart }: NumberRangePanelProps) {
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
        (values.data ?? []).map(({ value }) => Number(value)),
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
      {values.isPending ? (
        <HStack hAlign="center">
          <Spinner size="sm" />
        </HStack>
      ) : values.isLoadingError ? (
        <Text type="supporting" color="secondary">
          Could not load the slider.
        </Text>
      ) : (
        scale !== undefined && (
          // Remounted by Clear, to drop a move a held key has yet to apply.
          <RangeSlider
            key={`slider-${clearCount}`}
            field={field}
            scale={scale}
            bounds={bounds}
            onApply={apply}
          />
        )
      )}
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

/** Text rather than a number input, which would change or drop what was typed. */
function BoundInput({ label, unit, bound, hasNegative, onCommit }: BoundInputProps) {
  const [draft, setDraft] = useState(bound ?? '');
  const [shownBound, setShownBound] = useState(bound);
  const [isRefused, setIsRefused] = useState(false);
  if (shownBound !== bound) {
    setShownBound(bound);
    setDraft(bound ?? '');
    setIsRefused(false);
  }
  const commit = () => {
    const text = withDecimalPoint(draft.trim());
    if (text !== '' && parseNumber(text) === undefined) {
      setIsRefused(true);
      return;
    }
    setDraft(text);
    setIsRefused(false);
    onCommit(text === '' ? undefined : text);
  };

  return (
    <TextInput
      size="sm"
      width="100%"
      label={unit ? `${label} (${unit})` : label}
      inputMode={hasNegative ? 'text' : 'decimal'}
      value={draft}
      onChange={(value) => {
        setDraft(value);
        setIsRefused(false);
      }}
      onEnter={commit}
      onBlur={commit}
      status={isRefused ? { type: 'error', message: 'Not a number' } : undefined}
    />
  );
}

interface RangeSliderProps {
  field: FieldDefinition;
  scale: SliderScale;
  bounds: FieldBounds;
  onApply: (bounds: FieldBounds) => void;
}

function RangeSlider({ field, scale, bounds, onApply }: RangeSliderProps) {
  const resting = thumbPositions(scale, bounds);
  const [moved, setMoved] = useState<[number, number] | null>(null);
  // The thumbs follow the bounds again once these or the slider's ends change.
  const source = JSON.stringify([
    bounds,
    scale.first,
    scale.last,
    scale.valueAt(scale.first),
    scale.valueAt(scale.last),
  ]);
  const [shownSource, setShownSource] = useState(source);
  if (shownSource !== source) {
    setShownSource(source);
    setMoved(null);
  }
  // Where the thumbs were moved to and not yet applied.
  const pending = useRef<[number, number] | null>(null);
  const isKeyHeld = useRef(false);
  const applyThumbs = () => {
    if (pending.current === null) {
      return;
    }
    const next = boundsFromThumbs(scale, bounds, pending.current);
    pending.current = null;
    if (next.min === bounds.min && next.max === bounds.max) {
      setMoved(null);
    } else {
      onApply(next);
    }
  };
  const format = (position: number) => formatFacetValueLabel(field, String(scale.valueAt(position)));

  return (
    <VStack
      gap={1}
      // A held arrow key moves the thumb many times, and is applied once, when let go.
      // A key let go outside the slider would otherwise hold back every later drag.
      onPointerDownCapture={() => {
        isKeyHeld.current = false;
      }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) {
          isKeyHeld.current = false;
          applyThumbs();
        }
      }}
      onKeyDownCapture={(event) => {
        if (SLIDER_KEYS.test(event.key)) {
          isKeyHeld.current = true;
        }
      }}
      onKeyUp={(event) => {
        if (isKeyHeld.current && SLIDER_KEYS.test(event.key)) {
          isKeyHeld.current = false;
          applyThumbs();
        }
      }}
    >
      <Slider
        label={`${field.name} range`}
        isLabelHidden
        width="100%"
        min={scale.first}
        max={scale.last}
        value={moved ?? resting}
        formatValue={format}
        onChange={(next: [number, number]) => {
          pending.current = next;
          setMoved(next);
        }}
        onChangeEnd={(next: [number, number]) => {
          pending.current = next;
          if (!isKeyHeld.current) {
            applyThumbs();
          }
        }}
      />
      <HStack hAlign="between">
        <Text type="supporting" color="secondary">
          {format(scale.first)}
        </Text>
        <Text type="supporting" color="secondary">
          {format(scale.last)}
        </Text>
      </HStack>
    </VStack>
  );
}
