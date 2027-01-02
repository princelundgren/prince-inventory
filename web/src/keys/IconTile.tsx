import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import type { ComponentType, SVGProps } from 'react';

/** An icon on a tinted square, which marks a use of a key or a key itself. */
export function IconTile({ icon }: { icon: ComponentType<SVGProps<SVGSVGElement>> }) {
  return (
    <HStack
      padding={2}
      style={{ background: 'var(--color-accent-muted)', borderRadius: 'var(--radius-element)' }}
    >
      <Icon icon={icon} color="accent" />
    </HStack>
  );
}
