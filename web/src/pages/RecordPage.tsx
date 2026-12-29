import { HStack } from '@astryxdesign/core/HStack';
import { Heading } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef, type ReactNode } from 'react';
import { PageTitle } from './PageTitle';
import { useFocusIfLost, useFocusIfRemoved } from './use-focus-if-lost';

interface RecordPageProps {
  title: string;
  /** Shown beside the title. */
  badge?: ReactNode;
  children: ReactNode;
}

/** The frame of a page that shows what is stored. */
export function RecordPage({ title, badge, children }: RecordPageProps) {
  const page = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  useFocusIfLost(heading);
  useFocusIfRemoved(heading, page);

  return (
    <VStack ref={page} padding={6} gap={4}>
      <PageTitle page={title} />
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
