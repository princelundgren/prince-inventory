import { VStack } from '@astryxdesign/core/VStack';
import { useState, type ReactNode } from 'react';
import { AppliedInput } from './AppliedInput';
import { MAX_SEARCH_LENGTH, type ItemFilter } from './item-filter';
import { PanelHeader } from './PanelHeader';

export interface BuiltInPanelProps {
  filter: ItemFilter;
  onChange: (filter: ItemFilter) => void;
  headerStart?: ReactNode;
}

/** The text an item's name has to contain. */
export function NamePanel({ filter, onChange, headerStart }: BuiltInPanelProps) {
  // Remounts the input, to drop text that was never applied.
  const [clearCount, setClearCount] = useState(0);
  const apply = (name: string | undefined) => {
    if (name !== filter.name) {
      onChange({ ...filter, name, offset: undefined });
    }
  };
  return (
    <VStack gap={3}>
      <PanelHeader
        title="Name"
        headerStart={headerStart}
        onClear={
          filter.name === undefined
            ? undefined
            : () => {
                setClearCount(clearCount + 1);
                apply(undefined);
              }
        }
      />
      <AppliedInput
        key={clearCount}
        label="Name contains"
        applied={filter.name}
        // The server counts characters, not UTF-16 units.
        read={(text) => Array.from(text).slice(0, MAX_SEARCH_LENGTH).join('').trim()}
        refusal=""
        onCommit={apply}
      />
    </VStack>
  );
}
