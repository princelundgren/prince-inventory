import { HStack } from '@astryxdesign/core/HStack';
import { StackItem } from '@astryxdesign/core/Stack';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { AppliedInput } from './AppliedInput';
import { itemRangesQuery } from './items-query';
import type { BuiltInPanelProps } from './NamePanel';
import { sliderScale } from './number-range';
import { PanelHeader } from './PanelHeader';
import { RangeSlider } from './RangeSlider';

const BOUNDS = [
  { parameter: 'quantity_min', label: 'Min' },
  { parameter: 'quantity_max', label: 'Max' },
] as const;

/** A whole number as the address holds it, or `null` for other text. */
function readQuantity(text: string): string | null {
  return /^\d+$/.test(text) && Number.isSafeInteger(Number(text)) ? String(Number(text)) : null;
}

/** The lowest and highest quantity, both included. */
export function QuantityPanel({ filter, onChange, headerStart }: BuiltInPanelProps) {
  // Remounts the inputs, to drop text that was never applied.
  const [clearCount, setClearCount] = useState(0);
  const isActive = filter.quantity_min !== undefined || filter.quantity_max !== undefined;
  const ranges = useQuery(itemRangesQuery(filter, 'quantity'));
  const ends = ranges.data?.quantity;
  const scale = sliderScale(ends ? [ends.low, ends.high] : [], 'integer');
  return (
    <VStack gap={3}>
      <PanelHeader
        title="Quantity"
        headerStart={headerStart}
        onClear={
          isActive
            ? () => {
                setClearCount(clearCount + 1);
                onChange({
                  ...filter,
                  quantity_min: undefined,
                  quantity_max: undefined,
                  offset: undefined,
                });
              }
            : undefined
        }
      />
      <HStack key={clearCount} gap={2} vAlign="start">
        {BOUNDS.map(({ parameter, label }) => (
          <StackItem key={parameter} size="fill">
            <AppliedInput
              label={label}
              inputMode="numeric"
              applied={filter[parameter]?.toString()}
              read={readQuantity}
              refusal="Not a whole number"
              onCommit={(text) => {
                const quantity = text === undefined ? undefined : Number(text);
                if (quantity !== filter[parameter]) {
                  onChange({ ...filter, [parameter]: quantity, offset: undefined });
                }
              }}
            />
          </StackItem>
        ))}
      </HStack>
      {/* Remounted by Clear, to drop a move a held key has yet to apply. */}
      <RangeSlider
        key={`slider-${clearCount}`}
        label="Quantity range"
        query={ranges}
        scale={scale}
        bounds={{
          min: filter.quantity_min?.toString(),
          max: filter.quantity_max?.toString(),
        }}
        format={(shown, position) => String(shown.valueAt(position))}
        onApply={({ min, max }) =>
          onChange({
            ...filter,
            quantity_min: min === undefined ? undefined : Number(min),
            quantity_max: max === undefined ? undefined : Number(max),
            offset: undefined,
          })
        }
      />
    </VStack>
  );
}
