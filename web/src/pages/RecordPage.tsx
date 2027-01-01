import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef, type ReactNode } from 'react';
import { PageTitle } from './PageTitle';
import { useFocusIfLost, useFocusIfRemoved } from './use-focus-if-lost';

/** The most a record's page takes. */
const MAX_WIDTH = 1080;

interface RecordFrameProps {
  /** Above both columns. */
  notice?: ReactNode;
  gallery: ReactNode;
  /** Beside the gallery, or under it where there is no room for two columns. */
  summary: ReactNode;
  /** Under both columns. */
  children: ReactNode;
}

/** The two columns of a record's page and of its outline while it loads. */
export function RecordFrame({ notice, gallery, summary, children }: RecordFrameProps) {
  return (
    <VStack padding={6} gap={6} maxWidth={MAX_WIDTH}>
      {notice}
      <Grid columns={{ minWidth: 320, max: 2 }} gap={6} align="start">
        {gallery}
        {summary}
      </Grid>
      {children}
    </VStack>
  );
}

interface RecordPageProps {
  title: string;
  /** Shown beside the title. */
  badge?: ReactNode;
  /** A record with a gallery: its title and summary stand beside it, and the rest under both. */
  overview?: Omit<RecordFrameProps, 'children'>;
  children: ReactNode;
}

/**
 * The frame of a page that shows what is stored. Moves the focus to the title when the element
 * that had it is gone.
 */
export function RecordPage({ title, badge, overview, children }: RecordPageProps) {
  const page = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  useFocusIfLost(heading);
  useFocusIfRemoved(heading, page);

  const titleRow = (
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
  );

  return (
    <VStack ref={page}>
      <PageTitle page={title} />
      {overview ? (
        <RecordFrame
          {...overview}
          summary={
            <VStack gap={4}>
              {titleRow}
              {overview.summary}
            </VStack>
          }
        >
          {children}
        </RecordFrame>
      ) : (
        <VStack padding={6} gap={4}>
          {titleRow}
          {children}
        </VStack>
      )}
    </VStack>
  );
}
