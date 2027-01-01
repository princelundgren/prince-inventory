import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Stack, StackItem } from '@astryxdesign/core/Stack';
import { VStack } from '@astryxdesign/core/VStack';
import { NARROW_GALLERY, THUMBNAIL } from '../files/gallery-layout';
import { LoadingRegion } from './LoadingRegion';
import { RecordFrame } from './RecordPage';

/** The outline of the page of an item or a location while it loads, as for one with files. */
export function RecordSkeleton() {
  const isNarrow = useMediaQuery(NARROW_GALLERY);
  const thumbnails = (
    <Stack key="rail" direction={isNarrow ? 'horizontal' : 'vertical'} gap={2}>
      {[0, 1, 2].map((index) => (
        <Skeleton key={index} width={THUMBNAIL} height={THUMBNAIL} index={index} />
      ))}
    </Stack>
  );
  const preview = (
    <StackItem key="preview" size="fill">
      <AspectRatio ratio={1}>
        <Skeleton index={3} />
      </AspectRatio>
    </StackItem>
  );
  return (
    <LoadingRegion>
      <RecordFrame
        gallery={
          <Stack direction={isNarrow ? 'vertical' : 'horizontal'} gap={3}>
            {isNarrow ? [preview, thumbnails] : [thumbnails, preview]}
          </Stack>
        }
        summary={
          <VStack gap={4}>
            <VStack gap={1}>
              <Skeleton width="60%" height="var(--size-element-md)" index={4} />
              <Skeleton width="90%" height="var(--spacing-5)" index={4} />
            </VStack>
            <HStack gap={2}>
              <Skeleton width="25%" height="var(--size-element-md)" index={5} />
              <Skeleton width="25%" height="var(--size-element-md)" index={6} />
            </HStack>
            <Skeleton height="var(--spacing-12)" index={7} />
            {[8, 9, 10].map((index) => (
              <Skeleton key={index} width="80%" height="var(--spacing-5)" index={index} />
            ))}
          </VStack>
        }
      >
        <Skeleton height="var(--spacing-12)" index={11} />
      </RecordFrame>
    </LoadingRegion>
  );
}
