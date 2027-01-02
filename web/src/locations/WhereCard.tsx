import { Card } from '@astryxdesign/core/Card';
import { Center } from '@astryxdesign/core/Center';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { contentAddress, thumbnailAddress } from '../files/files-query';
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
  const location = useQuery(locationQuery(locationId)).data;
  const imageId = location?.primary_image_id ?? null;
  const [isViewing, setIsViewing] = useState(false);
  const src = imageId === null ? '' : thumbnailAddress(imageId, 'sm');
  const { showImage, onError } = useImageFallback(src);
  const canView = showImage && imageId !== null && location !== undefined;
  // Closed once its picture is gone, so that the next one does not open unasked.
  if (isViewing && !canView) {
    setIsViewing(false);
  }

  const square = (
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
          style={{ width: '100%', height: '100%', objectFit: 'contain', display: 'block' }}
        />
      ) : (
        <Icon icon={PinIcon} color="tertiary" />
      )}
    </Center>
  );

  return (
    <Card padding={3}>
      <HStack gap={3} vAlign="center">
        {canView ? (
          <>
            <ClickableCard
              label={`View picture of ${location.name}`}
              aria-haspopup="dialog"
              padding={0}
              onClick={() => setIsViewing(true)}
              style={{ flexShrink: 0, cursor: 'zoom-in' }}
            >
              {square}
            </ClickableCard>
            <Lightbox
              isOpen={isViewing}
              onOpenChange={setIsViewing}
              media={{ src: contentAddress(imageId), alt: location.name }}
              hasZoom
            />
          </>
        ) : (
          square
        )}
        <VStack gap={1} style={{ minWidth: 0 }}>
          <Text type="supporting">Where it is</Text>
          <LocationTrail id={locationId} />
        </VStack>
      </HStack>
    </Card>
  );
}
