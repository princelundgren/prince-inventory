import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { Field } from '@astryxdesign/core/Field';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useId, useRef, useState } from 'react';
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
  /** The photo the item already has, which is shown instead of any drawing. */
  storedPhotoId: number | null;
}

/** The picture of the item being made or changed: a drawing from the library, or its photo. */
export function PictureField(props: PictureFieldProps) {
  const { itemName, picture, onPictureChange, storedPhotoId } = props;
  const [isOpen, setIsOpen] = useState(false);
  const chooseButton = useRef<HTMLButtonElement>(null);
  const id = useId();
  const drawing = useDrawing(picture === '' ? null : picture);
  const hasStoredPhoto = storedPhotoId !== null;
  const preview = hasStoredPhoto ? thumbnailAddress(storedPhotoId, 'sm') : drawing.url;
  const { showImage, onError } = useImageFallback(preview ?? '');
  const shown = hasStoredPhoto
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
                  ...(!hasStoredPhoto && DRAWING_TILE),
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
        {hasStoredPhoto && (
          <Text type="supporting" color="secondary">
            A drawing shows only without a photo. Photos are added and removed on the item’s page.
          </Text>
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
