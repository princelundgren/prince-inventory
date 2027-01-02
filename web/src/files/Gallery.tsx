import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { useAnnounce, useMediaQuery } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { MoreMenu } from '@astryxdesign/core/MoreMenu';
import { SelectableCard } from '@astryxdesign/core/SelectableCard';
import { SelectableCardGroup } from '@astryxdesign/core/SelectableCardGroup';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useState } from 'react';
import { patchItem } from '../api/generated/client';
import type { Attachment, EntityType } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { FileIcon, PhotoIcon } from '../icons';
import { DRAWING_TILE } from '../pictures/drawing-tile';
import { ItemDrawing } from '../pictures/ItemDrawing';
import { AllFilesDialog } from './AllFilesDialog';
import { FadeInImage } from './FadeInImage';
import { fileKind, sizeText } from './file-kind';
import { DeleteFileDialog, FileButtons } from './FileButtons';
import { thumbnailAddress } from './files-query';
import { FileUpload } from './FileUpload';
import { coverOrder, galleryFiles, typeText } from './gallery-files';
import { NARROW_GALLERY, THUMBNAIL } from './gallery-layout';
import { lightboxImages, slideIndex } from './lightbox-media';
import { useImageFallback } from './use-image-fallback';

/** A thumbnail with its card around it, and room for the focus ring. */
const RAIL = `calc(${THUMBNAIL} + var(--spacing-5))`;
const DRAWING = 'drawing';

interface GalleryProps {
  entityType: EntityType;
  /** The ID of the item or location that has the files. */
  id: number;
  name: string;
  files: Attachment[];
  /** An item's pictures in order. Without it the images are shown oldest first, and none is a cover. */
  imageIds?: number[];
  /** An item's built-in drawing, shown while the record has no picture. */
  drawing?: { url: string | undefined; isPending: boolean };
}

/**
 * Every file of a record: thumbnails that pick what the large preview shows, and what can be done
 * with the picked one. Takes new files by button, drop and paste, so a page has at most one.
 */
export function Gallery({ entityType, id, name, files, imageIds, drawing }: GalleryProps) {
  const isNarrow = useMediaQuery(NARROW_GALLERY);
  const [pickedKey, setPickedKey] = useState<string>();
  const [isViewing, setIsViewing] = useState(false);
  const [isListing, setIsListing] = useState(false);
  const [deleting, setDeleting] = useState<Attachment>();

  const ordered = galleryFiles(files, imageIds);
  const media = lightboxImages(ordered);
  const hasDrawing =
    media.length === 0 && drawing !== undefined && (drawing.isPending || drawing.url !== undefined);
  const keys = [...(hasDrawing ? [DRAWING] : []), ...ordered.map((file) => String(file.id))];
  const shownKey = pickedKey !== undefined && keys.includes(pickedKey) ? pickedKey : keys[0];
  const shown = ordered.find((file) => String(file.id) === shownKey);
  const index = slideIndex(media, shown?.id ?? 0);
  const hasFiles = ordered.length > 0;
  // A dialog that lost what it shows is closed, so that the next file does not reopen it.
  if (isListing && !hasFiles) {
    setIsListing(false);
  }
  if (isViewing && media.length === 0) {
    setIsViewing(false);
  }

  const preview = (
    <VStack key="preview" gap={2} style={{ flex: 1, minWidth: 0 }}>
      <VStack style={{ position: 'relative' }}>
        {shownKey === undefined ? (
          <NoFiles />
        ) : shown === undefined ? (
          <ItemDrawing url={drawing?.url} />
        ) : fileKind(shown.mime_type) === 'image' ? (
          <PicturePreview
            file={shown}
            label={
              media.length > 1
                ? `View full-size picture ${index + 1} of ${media.length} of ${name}`
                : `View full-size picture of ${name}`
            }
            onOpen={() => setIsViewing(true)}
          />
        ) : (
          <FilePreview file={shown} />
        )}
        {hasFiles && (
          <Button
            label={`All files (${ordered.length})`}
            size="sm"
            aria-haspopup="dialog"
            onClick={() => setIsListing(true)}
            style={{
              position: 'absolute',
              insetInlineEnd: 'var(--spacing-2)',
              insetBlockEnd: 'var(--spacing-2)',
            }}
          />
        )}
      </VStack>
      {/* As tall without buttons as with them. */}
      <HStack gap={2} vAlign="center" wrap="wrap" style={{ minHeight: 'var(--size-element-sm)' }}>
        <Text type="supporting" style={{ flex: 1, minWidth: 0, overflowWrap: 'anywhere' }}>
          {shown
            ? `${shown.filename} · ${sizeText(shown.size_bytes)}`
            : hasFiles
              ? 'Built-in picture'
              : `${hasDrawing ? 'Built-in picture. ' : ''}Drop or paste files to add them.`}
        </Text>
        {shown && (
          <>
            <FileButtons file={shown} />
            <FileMenu
              itemId={entityType === 'item' ? id : undefined}
              file={shown}
              imageIds={imageIds ?? []}
              onDelete={() => setDeleting(shown)}
            />
          </>
        )}
      </HStack>
    </VStack>
  );

  const rail = (
    <Stack
      key="rail"
      direction={isNarrow ? 'horizontal' : 'vertical'}
      gap={2}
      // `contain` keeps the rail from making the row taller than the preview.
      style={isNarrow ? undefined : { width: RAIL, flexShrink: 0, contain: 'size' }}
    >
      {keys.length > 0 && (
        <VStack
          // Beside the thumbnails a scrollbar that takes room would not fit.
          style={
            isNarrow
              ? { minWidth: 0, overflowX: 'auto' }
              : { minHeight: 0, overflowY: 'auto', scrollbarWidth: 'none' }
          }
        >
          <SelectableCardGroup
            label={`Files of ${name}`}
            isLabelHidden
            orientation={isNarrow ? 'horizontal' : 'vertical'}
            // The cards stay square, with room around them for the focus ring the rail would clip.
            controlStyle={{
              alignItems: 'flex-start',
              flexWrap: 'nowrap',
              padding: 'var(--spacing-0-5)',
            }}
            value={shownKey ?? null}
            onChange={setPickedKey}
          >
            {keys.map((key, position) => {
              const file = ordered.find((each) => String(each.id) === key);
              return (
                <SelectableCard
                  key={key}
                  value={key}
                  label={`${file?.filename ?? 'Built-in picture'}, ${position + 1} of ${keys.length}`}
                  padding={0.5}
                  style={{ flexShrink: 0 }}
                  renderIndicator={() => null}
                >
                  <Thumbnail file={file} drawingUrl={drawing?.url} />
                </SelectableCard>
              );
            })}
          </SelectableCardGroup>
        </VStack>
      )}
      <FileUpload
        entityType={entityType}
        id={id}
        tileSize={`calc(${THUMBNAIL} + var(--spacing-1))`}
        // Under the thumbnails of a rail, which their group insets.
        tileStyle={isNarrow ? undefined : { marginInlineStart: 'var(--spacing-0-5)' }}
        onAdded={([first]) => first && setPickedKey(String(first.id))}
      />
    </Stack>
  );

  return (
    <VStack width="100%">
      {/* One element in both layouts, so that an upload keeps its state when the window is resized. */}
      <Stack direction={isNarrow ? 'vertical' : 'horizontal'} gap={3} align="stretch">
        {isNarrow ? [preview, rail] : [rail, preview]}
      </Stack>
      <Lightbox
        isOpen={isViewing}
        onOpenChange={setIsViewing}
        media={media}
        index={index}
        onIndexChange={(next) => setPickedKey(String(media[next]?.id))}
        hasZoom
      />
      <AllFilesDialog
        isOpen={isListing}
        onClose={() => setIsListing(false)}
        files={ordered}
        onDelete={setDeleting}
      />
      <DeleteFileDialog file={deleting} onClose={() => setDeleting(undefined)} />
    </VStack>
  );
}

interface FileMenuProps {
  /** The item whose cover the picture can be made, or none for a location. */
  itemId: number | undefined;
  file: Attachment;
  imageIds: number[];
  onDelete: () => void;
}

function FileMenu({ itemId, file, imageIds, onDelete }: FileMenuProps) {
  const announce = useAnnounce();
  const order = itemId === undefined ? undefined : coverOrder(file.id, imageIds);
  const makeCover = useWrite(
    async ({ item, ids, filename }: { item: number; ids: number[]; filename: string }) => {
      await patchItem(item, { picture_attachment_ids: ids });
      return filename;
    },
    (filename) => announce(`${filename} is now the cover`),
  );

  return (
    <MoreMenu
      label={`More: ${file.filename}`}
      size="sm"
      variant="secondary"
      isDisabled={makeCover.isPending}
      items={[
        ...(itemId !== undefined && order !== undefined
          ? [
              {
                label: 'Make cover',
                onClick: () => makeCover.mutate({ item: itemId, ids: order, filename: file.filename }),
              },
            ]
          : []),
        { label: 'Delete', onClick: onDelete },
      ]}
    />
  );
}

function PicturePreview({
  file,
  label,
  onOpen,
}: {
  file: Attachment;
  label: string;
  onOpen: () => void;
}) {
  const src = thumbnailAddress(file.id, 'lg');
  const { showImage, onError } = useImageFallback(src);

  return (
    <ClickableCard label={label} aria-haspopup="dialog" padding={0} width="100%" onClick={onOpen}>
      <AspectRatio
        ratio={1}
        fit={showImage ? 'contain' : undefined}
        style={{ backgroundColor: 'var(--color-background-muted)' }}
      >
        {showImage ? (
          <FadeInImage src={src} alt="" fetchPriority="high" decoding="async" onError={onError} />
        ) : (
          <Center width="100%" height="100%">
            <Icon icon={PhotoIcon} size="lg" color="tertiary" />
          </Center>
        )}
      </AspectRatio>
    </ClickableCard>
  );
}

function NoFiles() {
  return (
    <AspectRatio
      ratio={1}
      style={{
        backgroundColor: 'var(--color-background-muted)',
        borderRadius: 'var(--radius-container)',
      }}
    >
      <VStack width="100%" height="100%" gap={2} align="center" justify="center">
        <Icon icon={PhotoIcon} size="lg" color="tertiary" />
        <Text type="supporting">No files yet</Text>
      </VStack>
    </AspectRatio>
  );
}

function FilePreview({ file }: { file: Attachment }) {
  return (
    <AspectRatio
      ratio={1}
      style={{
        backgroundColor: 'var(--color-background-muted)',
        borderRadius: 'var(--radius-container)',
      }}
    >
      <VStack width="100%" height="100%" gap={2} padding={4} align="center" justify="center">
        <FileIcon width="25%" height="25%" aria-hidden="true" />
        <Text weight="bold" justify="center" style={{ overflowWrap: 'anywhere' }}>
          {file.filename}
        </Text>
        <Text type="supporting">
          {typeText(file)} · {sizeText(file.size_bytes)}
        </Text>
      </VStack>
    </AspectRatio>
  );
}

/** A square of the rail: the picture, the drawing when there is no picture, or the file's type. */
function Thumbnail({
  file,
  drawingUrl,
}: {
  file: Attachment | undefined;
  drawingUrl: string | undefined;
}) {
  const isImage = file !== undefined && fileKind(file.mime_type) === 'image';
  const src = file === undefined ? (drawingUrl ?? '') : isImage ? thumbnailAddress(file.id, 'sm') : '';
  const { showImage, onError } = useImageFallback(src);

  return (
    <Center
      width={THUMBNAIL}
      height={THUMBNAIL}
      style={{
        borderRadius: 'var(--radius-element)',
        overflow: 'hidden',
        backgroundColor: 'var(--color-background-muted)',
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
            objectFit: 'contain',
            display: 'block',
            ...(file === undefined && DRAWING_TILE),
          }}
        />
      ) : file === undefined || isImage ? (
        <Icon icon={PhotoIcon} size="sm" color="tertiary" />
      ) : (
        <VStack align="center">
          <Icon icon={FileIcon} size="sm" color="secondary" />
          <Text type="supporting" size="xsm">
            {typeText(file)}
          </Text>
        </VStack>
      )}
    </Center>
  );
}
