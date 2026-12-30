import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Center } from '@astryxdesign/core/Center';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { VStack } from '@astryxdesign/core/VStack';
import type { PageItemItemsItem } from '../api/generated/model';
import { FadeInImage } from '../files/FadeInImage';
import { thumbnailAddress } from '../files/files-query';
import { useImageFallback } from '../files/use-image-fallback';
import { PhotoIcon } from '../icons';
import { LocationLabel } from '../locations/LocationLabel';
import type { LocationOption } from '../locations/locations-query';
import { DRAWING_TILE } from '../pictures/drawing-tile';
import { useDrawing } from '../pictures/use-drawing';
import { QuantityControl } from './QuantityControl';

/** A location option, or fallback text while the location tree is loading or missing. */
export type ShownLocation = (id: number) => LocationOption | string;

interface ItemGalleryProps {
  items: PageItemItemsItem[];
  shownLocation: ShownLocation;
}

/** Responsive grid of item cards using `md` thumbnails and independent inline quantity controls. */
export function ItemGallery({ items, shownLocation }: ItemGalleryProps) {
  return (
    <Grid columns={{ minWidth: 220, max: 4 }} gap={4} role="list" aria-label="Items">
      {items.map((item) => (
        <ItemCard key={item.id} item={item} shownLocation={shownLocation} />
      ))}
    </Grid>
  );
}

interface ItemCardProps {
  item: PageItemItemsItem;
  shownLocation: ShownLocation;
}

function ItemCard({ item, shownLocation }: ItemCardProps) {
  const location = item.location_id === null ? null : shownLocation(item.location_id);

  return (
    <ClickableCard role="listitem" label={item.name} href={`/items/${item.id}`} padding={0}>
      <VStack height="100%">
        <GalleryMedia
          attachmentId={item.primary_image_id}
          picture={item.picture}
          name={item.name}
        />
        <VStack padding={3} gap={2} vAlign="between" style={{ flex: 1 }}>
          <VStack gap={1}>
            <HStack gap={2} vAlign="center" wrap="wrap">
              <Text weight="semibold" maxLines={2} style={{ overflowWrap: 'anywhere' }}>
                {item.name}
              </Text>
              {item.archived && <Token label="Archived" size="sm" />}
            </HStack>
            {location !== null &&
              (typeof location === 'string' ? (
                <Text
                  type="supporting"
                  color="secondary"
                  maxLines={1}
                  style={{ overflowWrap: 'anywhere' }}
                >
                  {location}
                </Text>
              ) : (
                <LocationLabel {...location} />
              ))}
          </VStack>
          <HStack hAlign="end" vAlign="center">
            <QuantityControl item={item} />
          </HStack>
        </VStack>
      </VStack>
    </ClickableCard>
  );
}

function GalleryMedia({
  attachmentId,
  picture,
  name,
}: {
  attachmentId: number | null;
  picture: string | null;
  name: string;
}) {
  const drawing = useDrawing(
    attachmentId === null ? picture : null,
    attachmentId === null ? name : undefined,
  );
  const src =
    attachmentId === null ? (drawing.url ?? '') : thumbnailAddress(attachmentId, 'md');
  const { showImage, onError } = useImageFallback(src);

  return (
    <AspectRatio
      ratio={4 / 3}
      fit={showImage ? (attachmentId === null ? 'contain' : 'cover') : undefined}
      style={{
        backgroundColor: 'var(--color-background-muted)',
        borderBottom: 'var(--border-width) solid var(--color-border)',
      }}
    >
      {showImage ? (
        <FadeInImage
          src={src}
          alt=""
          loading="lazy"
          decoding="async"
          onError={onError}
          // A drawing keeps a square tile of its own, with room around it.
          style={
            attachmentId === null
              ? {
                  ...DRAWING_TILE,
                  width: 'auto',
                  height: 'calc(100% - 2 * var(--spacing-3))',
                  aspectRatio: 1,
                  margin: 'var(--spacing-3) auto',
                }
              : undefined
          }
        />
      ) : (
        <Center width="100%" height="100%">
          <Icon icon={PhotoIcon} size="lg" color="tertiary" />
        </Center>
      )}
    </AspectRatio>
  );
}
