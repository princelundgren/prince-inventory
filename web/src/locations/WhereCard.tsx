import { Card } from '@astryxdesign/core/Card';
import { Center } from '@astryxdesign/core/Center';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { thumbnailAddress } from '../files/files-query';
import { useImageFallback } from '../files/use-image-fallback';
import { PinIcon } from '../icons';
import { locationQuery } from './locations-query';
import { LocationTrail } from './LocationTrail';

const SIDE = 'calc(var(--size-element-lg) * 2)';

/**
 * Where a record is: the picture of that location, or a pin, beside the way to it. The picture
 * is read apart from the page, which does not wait for it.
 */
export function WhereCard({ locationId }: { locationId: number }) {
  const imageId = useQuery(locationQuery(locationId)).data?.primary_image_id ?? null;
  const src = imageId === null ? '' : thumbnailAddress(imageId, 'sm');
  const { showImage, onError } = useImageFallback(src);

  return (
    <Card padding={3}>
      <HStack gap={3} vAlign="center">
        <Center
          width={SIDE}
          height={SIDE}
          style={{
            flexShrink: 0,
            overflow: 'hidden',
            borderRadius: 'var(--radius-element)',
            backgroundColor: 'var(--color-background-muted)',
          }}
        >
          {showImage ? (
            <img
              src={src}
              alt=""
              decoding="async"
              onError={onError}
              style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
            />
          ) : (
            <Icon icon={PinIcon} color="tertiary" />
          )}
        </Center>
        <VStack gap={1} style={{ minWidth: 0 }}>
          <Text type="supporting">Where it is</Text>
          <LocationTrail id={locationId} />
        </VStack>
      </HStack>
    </Card>
  );
}
