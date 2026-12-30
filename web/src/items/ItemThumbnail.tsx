import { Center } from '@astryxdesign/core/Center';
import { Icon } from '@astryxdesign/core/Icon';
import { thumbnailAddress } from '../files/files-query';
import { useImageFallback } from '../files/use-image-fallback';
import { PhotoIcon } from '../icons';
import { DRAWING_TILE } from '../pictures/drawing-tile';
import { useDrawing } from '../pictures/use-drawing';

interface ItemThumbnailProps {
  attachmentId: number | null;
  /** The item's picture id, whose drawing shows when there is no photo. */
  picture: string | null;
  /** The item's name, which a drawing is suggested from when there is no picture id. */
  name: string;
  /** The square's side, as a CSS length. */
  size?: string;
}

/**
 * Compact square thumbnail, as for an item row in List view: the photo, else the drawing, else a
 * placeholder frame, which also stands in for an image that fails to load.
 */
export function ItemThumbnail({
  attachmentId,
  picture,
  name,
  size = 'var(--size-element-lg)',
}: ItemThumbnailProps) {
  const drawing = useDrawing(
    attachmentId === null ? picture : null,
    attachmentId === null ? name : undefined,
  );
  const src =
    attachmentId === null ? (drawing.url ?? '') : thumbnailAddress(attachmentId, 'sm');
  const { showImage, onError } = useImageFallback(src);

  return (
    <Center
      width={size}
      height={size}
      style={{
        borderRadius: 'var(--radius-element)',
        overflow: 'hidden',
        backgroundColor: 'var(--color-background-muted)',
        border: 'var(--border-width) solid var(--color-border)',
        flexShrink: 0,
      }}
    >
      {showImage ? (
        <img
          src={src}
          alt=""
          loading="lazy"
          decoding="async"
          onError={onError}
          style={{
            width: '100%',
            height: '100%',
            objectFit: 'cover',
            display: 'block',
            ...(attachmentId === null && DRAWING_TILE),
          }}
        />
      ) : (
        <Icon icon={PhotoIcon} size="sm" color="tertiary" />
      )}
    </Center>
  );
}
