import { createReorderable } from '@astryxdesign/core';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { List, ListItem } from '@astryxdesign/core/List';
import { Text } from '@astryxdesign/core/Text';
import { Thumbnail } from '@astryxdesign/core/Thumbnail';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { filesQuery, thumbnailAddress } from '../files/files-query';
import { movedPicture, type Picture } from './picture-order';

interface PictureListProps {
  /** The item being changed, or nothing for a new one. */
  itemId?: number;
  pictures: Picture[];
  onChange: (pictures: Picture[]) => void;
  /** Called after a picture's row is removed, with the focus that was on it gone. */
  onRemoved: () => void;
}

/** The pictures in their order, which can be dragged or moved. Only new files can be removed. */
export function PictureList({ itemId, pictures, onChange, onRemoved }: PictureListProps) {
  const announce = useAnnounce();
  const hasSaved = pictures.some(({ file }) => file === undefined);
  const files = useQuery({
    ...filesQuery('item', itemId ?? 0),
    enabled: itemId !== undefined && hasSaved,
  });
  const reorderable = createReorderable<string | number>({
    onReorder: ({ key, to }) => onChange(movedPicture(pictures, key, to)),
  });
  const nameOf = ({ key, file }: Picture) =>
    file?.name ?? files.data?.find(({ id }) => id === key)?.filename ?? `Picture ${key}`;

  return (
    <List hasDividers reorderable={reorderable}>
      {pictures.map((picture, index) => {
        const name = nameOf(picture);
        const status = [index === 0 && 'Shown first', picture.file && 'Not saved yet']
          .filter(Boolean)
          .join(' · ');
        const hasActions = pictures.length > 1 || picture.file !== undefined;
        return (
          <ListItem
            key={picture.key}
            itemKey={picture.key}
            startContent={<PictureThumbnail picture={picture} />}
            // The label alone names the drag handle and its announcements.
            label={<Text style={{ overflowWrap: 'anywhere' }}>{name}</Text>}
            description={
              <VStack gap={1}>
                {status !== '' && (
                  <Text type="supporting" color="secondary">
                    {status}
                  </Text>
                )}
                {hasActions && (
                  <HStack gap={1} wrap="wrap">
                    {pictures.length > 1 && (
                      // Kept on the first row, so that the focus stays on it after the move.
                      <Button
                        label="Make first"
                        aria-label={`Make first: ${name}`}
                        size="sm"
                        isDisabled={index === 0}
                        onClick={() => {
                          onChange(movedPicture(pictures, picture.key, 0));
                          announce(`${name} is now first of ${pictures.length}`);
                        }}
                      />
                    )}
                    {picture.file && (
                      <Button
                        label="Remove"
                        aria-label={`Remove ${name}`}
                        size="sm"
                        variant="ghost"
                        onClick={() => {
                          onChange(pictures.filter((other) => other !== picture));
                          announce(`Removed ${name}`);
                          onRemoved();
                        }}
                      />
                    )}
                  </HStack>
                )}
              </VStack>
            }
          />
        );
      })}
    </List>
  );
}

function PictureThumbnail({ picture }: { picture: Picture }) {
  const { key, file } = picture;
  const [fileUrl, setFileUrl] = useState<string>();
  useEffect(() => {
    if (file === undefined) {
      return;
    }
    const url = URL.createObjectURL(file);
    setFileUrl(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);
  return (
    <Thumbnail src={file === undefined ? thumbnailAddress(Number(key), 'sm') : fileUrl} alt="" />
  );
}
