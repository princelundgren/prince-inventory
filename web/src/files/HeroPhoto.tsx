import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Center } from '@astryxdesign/core/Center';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { Icon } from '@astryxdesign/core/Icon';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { useMemo, useState } from 'react';
import type { Attachment } from '../api/generated/model';
import { PhotoIcon } from '../icons';
import { FadeInImage } from './FadeInImage';
import { thumbnailAddress } from './files-query';
import { heroLightboxState } from './lightbox-media';
import { useImageFallback } from './use-image-fallback';

interface HeroPhotoProps {
  primaryImageId: number;
  name: string;
  files: Attachment[];
}

/**
 * Displays an item or location's primary photo using the `lg` thumbnail and opens the untouched
 * full-resolution original in Astryx `Lightbox` when activated.
 */
export function HeroPhoto({ primaryImageId, name, files }: HeroPhotoProps) {
  const [shownId, setShownId] = useState<number>();

  const lightbox = useMemo(
    () => heroLightboxState(primaryImageId, name, files),
    [primaryImageId, name, files],
  );
  const shown = lightbox.media.findIndex(({ id }) => id === shownId);
  const src = thumbnailAddress(primaryImageId, 'lg');
  const { showImage, onError } = useImageFallback(src);

  return (
    <>
      <ClickableCard
        label={`View full-size picture of ${name}`}
        aria-haspopup="dialog"
        padding={0}
        width="100%"
        maxWidth={640}
        onClick={() => setShownId(lightbox.media[lightbox.initialIndex]?.id)}
      >
        <AspectRatio
          ratio={3 / 2}
          fit={showImage ? 'contain' : undefined}
          style={{ backgroundColor: 'var(--color-background-muted)' }}
        >
          {showImage ? (
            <FadeInImage
              src={src}
              alt=""
              fetchPriority="high"
              decoding="async"
              onError={onError}
            />
          ) : (
            <Center width="100%" height="100%">
              <Icon icon={PhotoIcon} size="lg" color="tertiary" />
            </Center>
          )}
        </AspectRatio>
      </ClickableCard>
      <Lightbox
        isOpen={shown !== -1}
        onOpenChange={(open) => {
          if (!open) {
            setShownId(undefined);
          }
        }}
        media={lightbox.media}
        index={Math.max(shown, 0)}
        onIndexChange={(next) => setShownId(lightbox.media[next]?.id)}
        hasZoom
      />
    </>
  );
}
