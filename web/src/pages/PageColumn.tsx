import { Card } from '@astryxdesign/core/Card';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { VStack } from '@astryxdesign/core/VStack';
import type { ReactNode } from 'react';

// Below Astryx's `md` breakpoint.
const NARROW_PAGE = '(max-width: 767px)';

/** The column of a page's cards, in the middle of the window. */
export function PageColumn({ maxWidth, children }: { maxWidth: number; children: ReactNode }) {
  const isNarrow = useMediaQuery(NARROW_PAGE);
  return (
    <VStack
      padding={isNarrow ? 3 : 6}
      gap={4}
      width="100%"
      maxWidth={maxWidth}
      style={{ marginInline: 'auto' }}
    >
      {children}
    </VStack>
  );
}

export function PageCard({ children }: { children: ReactNode }) {
  // Less on a phone, where the page's and the card's padding add up.
  const isNarrow = useMediaQuery(NARROW_PAGE);
  return <Card padding={isNarrow ? 3 : 5}>{children}</Card>;
}
