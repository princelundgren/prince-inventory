import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Heading } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef, type ReactNode } from 'react';
import { PinIcon } from '../icons';
import { PageTitle } from './PageTitle';
import { useFocusIfLost, useFocusIfRemoved } from './use-focus-if-lost';

/** The most a page laid out in two columns takes. */
export const OVERVIEW_MAX_WIDTH = 1080;

interface RecordPageProps {
  title: string;
  /** Shown beside the title. */
  badge?: ReactNode;
  /** Where the record is, shown under the title. */
  place?: ReactNode;
  /** Caps the page, for a record laid out in two columns. */
  hasOverview?: boolean;
  children: ReactNode;
}

/**
 * The frame of a page that shows what is stored. Moves the focus to the title when the element
 * that had it is gone.
 */
export function RecordPage({ title, badge, place, hasOverview = false, children }: RecordPageProps) {
  const page = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  useFocusIfLost(heading);
  useFocusIfRemoved(heading, page);

  return (
    <VStack ref={page} padding={6} gap={4} maxWidth={hasOverview ? OVERVIEW_MAX_WIDTH : undefined}>
      <PageTitle page={title} />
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
        {place && (
          <HStack gap={1} vAlign="center">
            <Icon icon={PinIcon} size="sm" color="secondary" />
            {place}
          </HStack>
        )}
      </VStack>
      {children}
    </VStack>
  );
}

interface RecordOverviewProps {
  photo?: ReactNode;
  description?: ReactNode;
  details?: ReactNode;
}

/**
 * The photo and description of a record beside its details, where there is room for both. Without
 * a photo there is one column.
 */
export function RecordOverview({ photo, description, details }: RecordOverviewProps) {
  if (!photo && !description && !details) {
    return null;
  }
  // One tree with or without a photo, so that the details keep their state when one comes or goes.
  return (
    <Grid columns={photo ? { minWidth: 320, max: 2 } : 1} gap={photo ? 6 : 4} align="start">
      {(photo || description) && (
        <VStack gap={4}>
          {photo}
          {description}
        </VStack>
      )}
      {details}
    </Grid>
  );
}
