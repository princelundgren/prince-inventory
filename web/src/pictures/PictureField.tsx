import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { Field } from '@astryxdesign/core/Field';
import { FileInput } from '@astryxdesign/core/FileInput';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useEffect, useId, useRef, useState } from 'react';
import { IMAGE_TYPES } from '../files/file-kind';
import { thumbnailAddress } from '../files/files-query';
import { useImageFallback } from '../files/use-image-fallback';
import { PhotoIcon } from '../icons';
import { DRAWING_TILE } from './drawing-tile';
import { PictureDialog } from './PictureDialog';
import { useDrawing } from './use-drawing';

interface PictureFieldProps {
  itemName: string;
  /** The id of the chosen name, or empty for none. */
  picture: string;
  onPictureChange: (picture: string) => void;
  /** The photo to upload once the item is saved. */
  photo: File | null;
  onPhotoChange: (photo: File | null) => void;
  /** The photo the item already has, which is shown instead of any drawing. */
  storedPhotoId: number | null;
}

/** The picture of the item being made or changed: a drawing from the library, or a new photo. */
export function PictureField(props: PictureFieldProps) {
  const { itemName, picture, onPictureChange, photo, onPhotoChange, storedPhotoId } = props;
  const [isOpen, setIsOpen] = useState(false);
  const chooseButton = useRef<HTMLButtonElement>(null);
  const id = useId();
  const drawing = useDrawing(picture === '' ? null : picture);
  const [photoUrl, setPhotoUrl] = useState<string>();

  useEffect(() => {
    if (photo === null) {
      return;
    }
    const url = URL.createObjectURL(photo);
    setPhotoUrl(url);
    return () => {
      URL.revokeObjectURL(url);
      setPhotoUrl(undefined);
    };
  }, [photo]);

  const hasStoredPhoto = storedPhotoId !== null;
  const preview =
    photoUrl ?? (hasStoredPhoto ? thumbnailAddress(storedPhotoId, 'sm') : drawing.url);
  const { showImage, onError } = useImageFallback(preview ?? '');
  const shown =
    photo !== null
      ? 'The new photo'
      : hasStoredPhoto
        ? 'The item’s photo'
        : (drawing.name ?? (drawing.isPending ? '' : picture || 'None'));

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
                src={preview}
                alt=""
                onError={onError}
                style={{
                  width: '100%',
                  height: '100%',
                  objectFit: 'cover',
                  ...(photoUrl === undefined && !hasStoredPhoto && DRAWING_TILE),
                }}
              />
            )}
          </Center>
          <VStack gap={2}>
            <Text style={{ overflowWrap: 'anywhere' }}>{shown}</Text>
            <HStack gap={2} wrap="wrap">
              <Button
                ref={chooseButton}
                label={picture === '' ? 'Choose drawing' : 'Change drawing'}
                aria-haspopup="dialog"
                onClick={() => setIsOpen(true)}
              />
              {picture !== '' && (
                <Button
                  label="Remove drawing"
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
        {hasStoredPhoto ? (
          <Text type="supporting" color="secondary">
            A drawing shows only without a photo. Photos are added and removed on the item’s page.
          </Text>
        ) : (
          <FileInput
            label="Add photo"
            placeholder="Take or choose a photo"
            accept={IMAGE_TYPES.join(',')}
            width="100%"
            value={photo}
            onChange={(files) => onPhotoChange([files ?? []].flat()[0] ?? null)}
          />
        )}
      </VStack>
      <PictureDialog
        isOpen={isOpen}
        onClose={() => setIsOpen(false)}
        itemName={itemName}
        chosen={picture}
        onChoose={onPictureChange}
      />
    </Field>
  );
}
