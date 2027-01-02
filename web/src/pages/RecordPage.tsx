import { Card } from '@astryxdesign/core/Card';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { StackItem } from '@astryxdesign/core/Stack';
import { Heading } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef, type ReactNode } from 'react';
import { NARROW_GALLERY } from '../files/gallery-layout';
import { Description } from '../text/Description';
import { PageTitle } from './PageTitle';
import { useFocusIfLost, useFocusIfRemoved } from './use-focus-if-lost';

/** The most a record's page takes. */
const MAX_WIDTH = 1080;

// The columns share a row 58 to 42, and wrap where both bases do not fit.
const GALLERY_COLUMN = { flex: '58 1 377px', minWidth: 0 };
const SUMMARY_COLUMN = { flex: '42 1 273px', minWidth: 0 };

interface RecordFrameProps {
  /** Above both columns. */
  notice?: ReactNode;
  gallery: ReactNode;
  /** Beside the gallery, or under it where there is no room for two columns. */
  summary: ReactNode;
  /** Under both columns, in a card of its own. */
  children: ReactNode;
}

/** The two cards of a record's page and of its outline while it loads. */
export function RecordFrame({ notice, gallery, summary, children }: RecordFrameProps) {
  const isNarrow = useMediaQuery(NARROW_GALLERY);
  // Less on a phone, where the page's and the card's padding add up.
  const padding = isNarrow ? 3 : 5;
  return (
    <VStack
      padding={isNarrow ? 3 : 6}
      gap={4}
      width="100%"
      maxWidth={MAX_WIDTH}
      style={{ marginInline: 'auto' }}
    >
      {notice}
      <Card padding={padding}>
        <HStack gap={6} vAlign="start" wrap="wrap">
          <StackItem style={GALLERY_COLUMN}>{gallery}</StackItem>
          <StackItem style={SUMMARY_COLUMN}>{summary}</StackItem>
        </HStack>
      </Card>
      <Card padding={padding}>{children}</Card>
    </VStack>
  );
}

interface RecordPageProps {
  title: string;
  /** Shown beside the title. */
  badge?: ReactNode;
  /** Directly under the title, its web addresses as links. */
  description?: string;
  /** A record with a gallery: its title and summary stand beside it, and the rest under both. */
  overview?: Omit<RecordFrameProps, 'children'>;
  children: ReactNode;
}

/**
 * The frame of a page that shows what is stored. Moves the focus to the title when the element
 * that had it is gone.
 */
export function RecordPage({ title, badge, description, overview, children }: RecordPageProps) {
  const page = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  useFocusIfLost(heading);
  useFocusIfRemoved(heading, page);

  const titleBlock = (
    <VStack gap={1}>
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
      {description && <Description text={description} />}
    </VStack>
  );

  return (
    <VStack ref={page}>
      <PageTitle page={title} />
      {overview ? (
        <RecordFrame
          {...overview}
          summary={
            <VStack gap={4}>
              {titleBlock}
              {overview.summary}
            </VStack>
          }
        >
          {children}
        </RecordFrame>
      ) : (
        <VStack padding={6} gap={4}>
          {titleBlock}
          {children}
        </VStack>
      )}
    </VStack>
  );
}
