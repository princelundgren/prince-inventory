import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Center } from '@astryxdesign/core/Center';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { Icon } from '@astryxdesign/core/Icon';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { SelectableCard } from '@astryxdesign/core/SelectableCard';
import { SelectableCardGroup } from '@astryxdesign/core/SelectableCardGroup';
import { VStack } from '@astryxdesign/core/VStack';
import { useMemo, useState } from 'react';
import type { Attachment } from '../api/generated/model';
import { PhotoIcon } from '../icons';
import { ItemThumbnail } from '../items/ItemThumbnail';
import { FadeInImage } from './FadeInImage';
import { thumbnailAddress } from './files-query';
import { heroLightboxState, pictureSlides, slideIndex } from './lightbox-media';
import { useImageFallback } from './use-image-fallback';

interface HeroPhotoProps {
  primaryImageId: number;
  name: string;
  files: Attachment[];
  /**
   * An item's pictures in order, `primaryImageId` first. With more than one, thumbnails under the
   * photo pick the one shown. Without the list, the photo is always `primaryImageId`.
   */
  imageIds?: number[];
}

/**
 * Displays an item or location's photo using the `lg` thumbnail and opens the untouched
 * full-resolution original in Astryx `Lightbox` when activated. The lightbox steps through the
 * record's other images, and an item's photo follows it.
 */
export function HeroPhoto({ primaryImageId, name, files, imageIds }: HeroPhotoProps) {
  const [pickedId, setPickedId] = useState<number>();
  const [isOpen, setIsOpen] = useState(false);

  const media = useMemo(
    () =>
      imageIds === undefined
        ? heroLightboxState(primaryImageId, name, files).media
        : pictureSlides(imageIds, name, files),
    [primaryImageId, name, files, imageIds],
  );
  const index = slideIndex(media, pickedId ?? primaryImageId);
  const shownId = imageIds === undefined ? primaryImageId : (media[index]?.id ?? primaryImageId);
  const hasSeveral = imageIds !== undefined && imageIds.length > 1;
  const src = thumbnailAddress(shownId, 'lg');
  const { showImage, onError } = useImageFallback(src);

  return (
    <VStack gap={2} maxWidth={640}>
      <ClickableCard
        label={
          hasSeveral
            ? `View full-size picture ${index + 1} of ${media.length} of ${name}`
            : `View full-size picture of ${name}`
        }
        aria-haspopup="dialog"
        padding={0}
        width="100%"
        onClick={() => {
          if (imageIds === undefined) {
            setPickedId(undefined);
          }
          setIsOpen(true);
        }}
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
      {hasSeveral && (
        <SelectableCardGroup
          label={`Pictures of ${name}`}
          isLabelHidden
          value={String(shownId)}
          onChange={(id) => setPickedId(Number(id))}
        >
          {media.map(({ id }, position) => (
            <SelectableCard
              key={id}
              value={String(id)}
              label={`Picture ${position + 1} of ${media.length}`}
              padding={0.5}
              renderIndicator={() => null}
            >
              <ItemThumbnail
                attachmentId={id}
                picture={null}
                name={name}
                size="calc(var(--size-element-lg) * 1.5)"
              />
            </SelectableCard>
          ))}
        </SelectableCardGroup>
      )}
      <Lightbox
        isOpen={isOpen}
        onOpenChange={setIsOpen}
        media={media}
        index={index}
        onIndexChange={(next) => setPickedId(media[next]?.id)}
        hasZoom
      />
    </VStack>
  );
}
