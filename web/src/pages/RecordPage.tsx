import { HStack } from '@astryxdesign/core/HStack';
import { Heading } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef, type ReactNode } from 'react';
import { useFocusIfLost } from './use-focus-if-lost';

interface RecordPageProps {
  title: string;
  /** Shown beside the title. */
  badge?: ReactNode;
  children: ReactNode;
}

/** The frame of the page of one item or location. */
export function RecordPage({ title, badge, children }: RecordPageProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  useFocusIfLost(heading);

  return (
    <VStack padding={6} gap={4}>
      <HStack gap={3} vAlign="center" wrap="wrap">
        <Heading
          level={1}
          ref={heading}
          tabIndex={-1}
          style={{ outline: 'none', overflowWrap: 'anywhere' }}
        >
          {title}
        </Heading>
        {badge}
      </HStack>
      {children}
    </VStack>
  );
}
