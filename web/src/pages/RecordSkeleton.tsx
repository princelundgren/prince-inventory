import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { HStack } from '@astryxdesign/core/HStack';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { VStack } from '@astryxdesign/core/VStack';
import { LoadingRegion } from './LoadingRegion';
import { OVERVIEW_MAX_WIDTH, RecordOverview } from './RecordPage';

/** The outline of the page of an item or a location while it loads, as for one with a photo. */
export function RecordSkeleton() {
  return (
    <VStack padding={6} maxWidth={OVERVIEW_MAX_WIDTH}>
      <LoadingRegion>
        <VStack gap={2}>
          <Skeleton width="60%" height="var(--size-element-md)" />
          <Skeleton width="40%" height="var(--spacing-5)" index={1} />
        </VStack>
        <HStack gap={2}>
          <Skeleton width="25%" height="var(--size-element-md)" index={2} />
          <Skeleton width="25%" height="var(--size-element-md)" index={3} />
        </HStack>
        <RecordOverview
          photo={
            <VStack maxWidth={640}>
              <AspectRatio ratio={3 / 2}>
                <Skeleton index={4} />
              </AspectRatio>
            </VStack>
          }
          details={
            <VStack gap={4}>
              {[5, 6, 7, 8, 9].map((index) => (
                <Skeleton key={index} width="80%" height="var(--spacing-5)" index={index} />
              ))}
            </VStack>
          }
        />
        <Skeleton height="var(--spacing-12)" index={10} />
      </LoadingRegion>
    </VStack>
  );
}
