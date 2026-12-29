import { Center } from '@astryxdesign/core/Center';
import { Icon } from '@astryxdesign/core/Icon';
import { thumbnailAddress } from '../files/files-query';
import { useImageFallback } from '../files/use-image-fallback';
import { PhotoIcon } from '../icons';

/**
 * Compact square thumbnail for an item row in List view, falling back to a consistent placeholder
 * frame when the item has no photo or the thumbnail fails to load.
 */
export function ItemThumbnail({ attachmentId }: { attachmentId: number | null }) {
  const src = attachmentId === null ? '' : thumbnailAddress(attachmentId, 'sm');
  const { showImage, onError } = useImageFallback(src);

  return (
    <Center
      width="var(--size-element-lg)"
      height="var(--size-element-lg)"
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
          style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
        />
      ) : (
        <Icon icon={PhotoIcon} size="sm" color="tertiary" />
      )}
    </Center>
  );
}
