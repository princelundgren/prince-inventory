import { Button } from '@astryxdesign/core/Button';
import { Center } from '@astryxdesign/core/Center';
import { Field } from '@astryxdesign/core/Field';
import { FileInput } from '@astryxdesign/core/FileInput';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useId, useRef, useState } from 'react';
import type { Item } from '../api/generated/model';
import { IMAGE_TYPES } from '../files/file-kind';
import { useImageFallback } from '../files/use-image-fallback';
import { PhotoIcon } from '../icons';
import { DRAWING_TILE } from './drawing-tile';
import { PictureDialog } from './PictureDialog';
import { PictureList } from './PictureList';
import { withFiles, type Picture } from './picture-order';
import { useDrawing } from './use-drawing';

interface PictureFieldProps {
  /** The item being changed, or nothing for a new one. */
  item?: Item;
  itemName: string;
  /** The id of the chosen built-in picture, or empty for none. */
  picture: string;
  onPictureChange: (picture: string) => void;
  /** The item's pictures and the files to upload once it is saved, in their order. */
  pictures: Picture[];
  onPicturesChange: (pictures: Picture[]) => void;
}

/**
 * The pictures of the item being made or changed: uploads in an order, and a built-in one that
 * shows only while there are none.
 */
export function PictureField(props: PictureFieldProps) {
  const { item, itemName, picture, onPictureChange, pictures, onPicturesChange } = props;
  const [isOpen, setIsOpen] = useState(false);
  const chooseButton = useRef<HTMLButtonElement>(null);
  const id = useId();
  const hasPhotos = pictures.length > 0;
  const builtIn = useDrawing(
    picture || null,
    !hasPhotos && picture === '' ? itemName : undefined,
  );
  const { showImage, onError } = useImageFallback(builtIn.url ?? '');
  const caption =
    picture !== ''
      ? (builtIn.name ?? (builtIn.isPending ? '' : picture))
      : builtIn.name === undefined
        ? 'No picture'
        : `Suggested: ${builtIn.name}`;
  const hasSaved = pictures.some(({ file }) => file === undefined);
  const note = [
    picture !== '' && 'The built-in picture shows only while there are no photos.',
    hasSaved && 'Uploaded pictures are removed under Files on the item’s page.',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <Field label="Picture" inputID={`${id}-group`} labelID={`${id}-label`} isGroupLabel>
      <VStack gap={2} role="group" aria-labelledby={`${id}-label`} id={`${id}-group`}>
        {hasPhotos && (
          <PictureList
            itemId={item?.id}
            pictures={pictures}
            onChange={onPicturesChange}
            onRemoved={() => chooseButton.current?.focus()}
          />
        )}
        <HStack gap={3} vAlign="center">
          {!hasPhotos && (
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
                  src={builtIn.url}
                  alt=""
                  onError={onError}
                  style={{ width: '100%', height: '100%', objectFit: 'cover', ...DRAWING_TILE }}
                />
              )}
            </Center>
          )}
          <VStack gap={2}>
            {(!hasPhotos || picture !== '') && (
              <Text style={{ overflowWrap: 'anywhere' }}>
                {hasPhotos ? `Built-in: ${caption}` : caption}
              </Text>
            )}
            <HStack gap={2} wrap="wrap">
              <Button
                ref={chooseButton}
                label="Choose built-in picture"
                aria-haspopup="dialog"
                onClick={() => setIsOpen(true)}
              />
              {picture !== '' && (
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
          placeholder="Drop images here, or click to choose"
          accept={IMAGE_TYPES.join(',')}
          isMultiple
          width="100%"
          value={[]}
          onChange={(files) => onPicturesChange(withFiles(pictures, [files ?? []].flat()))}
        />
        {hasPhotos && note !== '' && (
          <Text type="supporting" color="secondary">
            {note}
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
