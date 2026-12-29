import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { Icon } from '@astryxdesign/core/Icon';
import { Lightbox } from '@astryxdesign/core/Lightbox';
import { Link } from '@astryxdesign/core/Link';
import { List, ListItem } from '@astryxdesign/core/List';
import { Heading, Text } from '@astryxdesign/core/Text';
import { Timestamp } from '@astryxdesign/core/Timestamp';
import { VStack } from '@astryxdesign/core/VStack';
import { useState } from 'react';
import { deleteAttachment } from '../api/generated/client';
import type { Attachment, EntityType } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { PhotoIcon } from '../icons';
import { fileKind, sizeText } from './file-kind';
import { contentAddress, thumbnailAddress } from './files-query';
import { FileUpload } from './FileUpload';
import { useImageFallback } from './use-image-fallback';

interface FileListProps {
  entityType: EntityType;
  /** The ID of the item or location that has the files. */
  id: number;
  files: Attachment[];
}

/**
 * The files of a record, which can be added and deleted: images to enlarge, PDFs to open in a new
 * tab and others to download.
 */
export function FileList({ entityType, id, files }: FileListProps) {
  const [shownId, setShownId] = useState<number>();
  const images = files.filter(({ mime_type }) => fileKind(mime_type) === 'image');
  const shown = images.findIndex(({ id }) => id === shownId);

  return (
    <VStack gap={2}>
      <Heading level={2}>Files</Heading>
      {files.length === 0 ? (
        <Text color="secondary">No files yet</Text>
      ) : (
        <List hasDividers>
          {files.map((file) => (
            <ListItem
              key={file.id}
              startContent={
                fileKind(file.mime_type) === 'image' && (
                  <FilePreview file={file} onOpen={() => setShownId(file.id)} />
                )
              }
              label={
                <Text style={{ overflowWrap: 'anywhere' }}>
                  <FileName file={file} />
                </Text>
              }
              description={
                <Text type="supporting">
                  {sizeText(file.size_bytes)} · added{' '}
                  <Timestamp value={file.created_at} format="date" />
                </Text>
              }
              endContent={<DeleteButton file={file} />}
            />
          ))}
        </List>
      )}
      <FileUpload entityType={entityType} id={id} />
      <Lightbox
        isOpen={shown !== -1}
        onOpenChange={() => setShownId(undefined)}
        media={images.map(({ id, filename }) => ({
          src: contentAddress(id),
          alt: filename,
          caption: filename,
        }))}
        index={Math.max(shown, 0)}
        onIndexChange={(index) => setShownId(images[index]?.id)}
        hasZoom
      />
    </VStack>
  );
}

function FilePreview({ file, onOpen }: { file: Attachment; onOpen: () => void }) {
  const src = thumbnailAddress(file.id, 'sm');
  const { showImage, onError } = useImageFallback(src);

  return (
    <ClickableCard
      label={`View ${file.filename}`}
      aria-haspopup="dialog"
      padding={0}
      width="var(--size-element-lg)"
      height="var(--size-element-lg)"
      onClick={onOpen}
      style={{
        overflow: 'hidden',
        backgroundColor: 'var(--color-background-muted)',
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
        <Center width="100%" height="100%">
          <Icon icon={PhotoIcon} size="sm" color="tertiary" />
        </Center>
      )}
    </ClickableCard>
  );
}

function FileName({ file: { id, filename, mime_type } }: { file: Attachment }) {
  const address = contentAddress(id);
  switch (fileKind(mime_type)) {
    case 'image':
      return filename;
    case 'pdf':
      // Not the router's link, which under hash routing would prepend `#` to the file URL.
      return (
        <Link as="a" href={address} isExternalLink>
          {filename}
        </Link>
      );
    case 'other':
      // Not the router's link, which would look for a page of the app at this address.
      return (
        <Link as="a" href={address} download={filename}>
          {filename}
        </Link>
      );
  }
}

function DeleteButton({ file: { id, filename } }: { file: Attachment }) {
  const announce = useAnnounce();
  const [isAsking, setIsAsking] = useState(false);
  const remove = useWrite(
    async () => {
      try {
        await deleteAttachment(id);
      } finally {
        setIsAsking(false);
      }
    },
    () => announce(`Deleted ${filename}`),
  );

  return (
    <>
      <Button
        label={`Delete ${filename}`}
        size="sm"
        variant="ghost"
        isLoading={remove.isPending}
        onClick={() => setIsAsking(true)}
      >
        Delete
      </Button>
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={() => {
          if (!remove.isPending) {
            setIsAsking(false);
          }
        }}
        title={`Delete ${filename}?`}
        description="This cannot be undone."
        actionLabel="Delete"
        isActionLoading={remove.isPending}
        onAction={() => remove.mutate()}
      />
    </>
  );
}
