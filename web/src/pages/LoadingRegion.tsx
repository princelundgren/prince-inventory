import { Spinner } from '@astryxdesign/core/Spinner';
import { VisuallyHidden } from '@astryxdesign/core/VisuallyHidden';
import { VStack } from '@astryxdesign/core/VStack';
import type { ReactNode } from 'react';

/**
 * Skeletons for content that is loading. Screen readers get a spinner's name and announcement in
 * their place, and nothing of what is in `children`, so put no control there.
 */
export function LoadingRegion({ children }: { children: ReactNode }) {
  return (
    <VStack gap={4}>
      <VisuallyHidden>
        <Spinner />
      </VisuallyHidden>
      <VStack gap={4} aria-hidden="true">
        {children}
      </VStack>
    </VStack>
  );
}
