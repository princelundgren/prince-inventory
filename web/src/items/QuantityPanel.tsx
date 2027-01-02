import { HStack } from '@astryxdesign/core/HStack';
import { StackItem } from '@astryxdesign/core/Stack';
import { VStack } from '@astryxdesign/core/VStack';
import { useState } from 'react';
import { AppliedInput } from './AppliedInput';
import type { BuiltInPanelProps } from './NamePanel';
import { PanelHeader } from './PanelHeader';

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
    </VStack>
  );
}
