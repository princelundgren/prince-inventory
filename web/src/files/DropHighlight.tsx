import { Card } from '@astryxdesign/core/Card';
import { Center } from '@astryxdesign/core/Center';
import { Text } from '@astryxdesign/core/Text';
import type { Box } from './drop-files';

/** Frames where dragged files can be dropped. It takes no pointer events, so the drag goes on. */
export function DropHighlight({ box }: { box: Box }) {
  return (
    <Center
      style={{
        ...box,
        position: 'fixed',
        boxSizing: 'border-box',
        zIndex: 1,
        pointerEvents: 'none',
        border: 'calc(var(--border-width) * 2) dashed var(--color-accent)',
        borderRadius: 'var(--radius-container)',
        backgroundColor: 'color-mix(in srgb, var(--color-accent) 12%, transparent)',
      }}
    >
      <Card padding={4} elevation="med">
        <Text weight="bold">Drop to add files</Text>
      </Card>
    </Center>
  );
}
