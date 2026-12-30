import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { Field } from '@astryxdesign/core/Field';
import { FileInput } from '@astryxdesign/core/FileInput';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useEffect, useId, useRef, useState } from 'react';
import type { Item } from '../api/generated/model';
import { IMAGE_TYPES } from '../files/file-kind';
import { thumbnailAddress } from '../files/files-query';
import { useImageFallback } from '../files/use-image-fallback';
import { PhotoIcon } from '../icons';
import { DRAWING_TILE } from './drawing-tile';
import { picturePreview } from './picture-choice';
import { PictureDialog } from './PictureDialog';
import { useDrawing } from './use-drawing';

interface PictureFieldProps {
  /** The item being changed, or nothing for a new one. */
  item?: Item;
  itemName: string;
  /** The id of the chosen built-in picture, or empty for none. */
  picture: string;
  onPictureChange: (picture: string) => void;
  /** The file to upload once the item is saved. */
  upload: File | null;
  onUploadChange: (upload: File | null) => void;
}

/**
 * The picture of the item being made or changed: an upload or a built-in one. Choosing a built-in
 * picture drops the upload; the form is to leave `picture` unsent while there is an upload.
 */
export function PictureField(props: PictureFieldProps) {
  const { item, itemName, picture, onPictureChange, upload, onUploadChange } = props;
  const [isOpen, setIsOpen] = useState(false);
  const chooseButton = useRef<HTMLButtonElement>(null);
  const id = useId();
  const preview = picturePreview({
    upload,
    picture,
    shownUploadId: item?.primary_image_id ?? null,
  });
  const builtIn = useDrawing(
    preview.kind === 'built-in' ? preview.id : null,
    preview.kind === 'suggested' ? itemName : undefined,
  );
  const [uploadUrl, setUploadUrl] = useState<string>();

  useEffect(() => {
    if (upload === null) {
      return;
    }
    const url = URL.createObjectURL(upload);
    setUploadUrl(url);
    return () => {
      URL.revokeObjectURL(url);
      setUploadUrl(undefined);
    };
  }, [upload]);

  const isBuiltIn = preview.kind === 'built-in' || preview.kind === 'suggested';
  const source =
    preview.kind === 'new-upload'
      ? uploadUrl
      : preview.kind === 'uploaded'
        ? thumbnailAddress(preview.attachmentId, 'sm')
        : builtIn.url;
  const { showImage, onError } = useImageFallback(source ?? '');
  const caption = {
    'new-upload': 'Your upload',
    uploaded: 'Uploaded picture',
    'built-in': builtIn.name ?? (builtIn.isPending ? '' : picture),
    suggested: builtIn.name === undefined ? 'No picture' : `Suggested: ${builtIn.name}`,
  }[preview.kind];

  return (
    <Field label="Picture" inputID={`${id}-group`} labelID={`${id}-label`} isGroupLabel>
      <VStack gap={2} role="group" aria-labelledby={`${id}-label`} id={`${id}-group`}>
        <HStack gap={3} vAlign="center">
          <Center
            width={72}
            height={72}
            style={{
              borderRadius: 'var(--radius-element)',
              overflow: 'hidden',
              backgroundColor: 'var(--color-background-muted)',
              border: 'var(--border-width) solid var(--color-border)',
              flexShrink: 0,
            }}
          >
            {!showImage ? (
              <Icon icon={PhotoIcon} size="md" color="tertiary" />
            ) : (
              <img
                src={source}
                alt=""
                onError={onError}
                style={{
                  width: '100%',
                  height: '100%',
                  objectFit: 'cover',
                  ...(isBuiltIn && DRAWING_TILE),
                }}
              />
            )}
          </Center>
          <VStack gap={2}>
            <Text style={{ overflowWrap: 'anywhere' }}>{caption}</Text>
            <HStack gap={2} wrap="wrap">
              <Button
                ref={chooseButton}
                label="Choose built-in picture"
                aria-haspopup="dialog"
                onClick={() => setIsOpen(true)}
              />
              {upload === null && picture !== '' && (
                <Button
                  label="Remove built-in picture"
                  variant="ghost"
                  onClick={() => {
                    chooseButton.current?.focus();
                    onPictureChange('');
                  }}
                />
              )}
            </HStack>
          </VStack>
        </HStack>
        <FileInput
          mode="dropzone"
          label="Upload your own"
          placeholder="Drop an image here, or click to choose"
          accept={IMAGE_TYPES.join(',')}
          width="100%"
          value={upload}
          onChange={(files) => onUploadChange([files ?? []].flat()[0] ?? null)}
        />
        {preview.kind === 'uploaded' && (
          <Text type="supporting" color="secondary">
            {picture !== '' && 'The built-in picture shows only while there are no photos. '}
            Uploaded pictures are removed under Files on the item’s page.
          </Text>
        )}
      </VStack>
      <PictureDialog
        isOpen={isOpen}
        onClose={() => setIsOpen(false)}
        itemName={itemName}
        chosen={picture}
        onChoose={(chosen) => {
          onUploadChange(null);
          onPictureChange(chosen);
        }}
      />
    </Field>
  );
}
