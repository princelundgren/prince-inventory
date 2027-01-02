import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Text } from '@astryxdesign/core/Text';
import type { ReactNode } from 'react';

interface PanelHeaderProps {
  title: string;
  /** In place of the title, such as the way back to the list of filters. */
  headerStart?: ReactNode;
  /** Absent while there is nothing to clear. */
  onClear?: () => void;
}

export function PanelHeader({ title, headerStart, onClear }: PanelHeaderProps) {
  if (headerStart === undefined && onClear === undefined) {
    return null;
  }
  return (
    <HStack hAlign="between" vAlign="center" gap={2}>
      {headerStart ?? <Text type="supporting">{title}</Text>}
      {onClear !== undefined && (
        <Button
          size="sm"
          variant="ghost"
          label="Clear"
          // Keeps the focus in an input, whose blur would apply its text before the click.
          onMouseDown={(event) => event.preventDefault()}
          onClick={onClear}
        />
      )}
    </HStack>
  );
}
