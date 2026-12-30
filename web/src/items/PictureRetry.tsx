import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { FileInput } from '@astryxdesign/core/FileInput';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { patchItem } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { IMAGE_TYPES } from '../files/file-kind';
import { uploadPictures, type PictureFailure } from './item-picture';

interface PictureRetryProps {
  item: Item;
  failure: PictureFailure;
}

/**
 * Says that the item was saved without all of its pictures or their order, and takes the images or
 * sends the order again. The page is to drop it once the item's pictures change.
 */
export function PictureRetry({ item, failure }: PictureRetryProps) {
  const { reason, isFirst, order } = failure;
  const announce = useAnnounce();
  const upload = useWrite(
    (files: File[]) => uploadPictures(item, files, isFirst),
    () => announce('Added the pictures'),
  );
  const reorder = useWrite(
    (ids: number[]) => patchItem(item.id, { picture_attachment_ids: ids }),
    () => announce('Saved the order'),
  );
  return (
    <Banner
      status="error"
      title={
        order
          ? 'The item was saved, but the order of its pictures was not'
          : 'The item was saved, but not all its pictures were added'
      }
      description={reason}
      collapsible={false}
      endContent={
        order && (
          <Button
            label="Try again"
            isLoading={reorder.isPending}
            onClick={() => reorder.mutate(order)}
          />
        )
      }
    >
      {order === undefined && (
        <FileInput
          mode="dropzone"
          label="Upload them again"
          placeholder="Drop images here, or click to choose"
          accept={IMAGE_TYPES.join(',')}
          isMultiple
          value={upload.isPending ? upload.variables : []}
          onChange={(chosen) => {
            const files = [chosen ?? []].flat();
            if (files.length > 0 && !upload.isPending) {
              upload.mutate(files);
            }
          }}
          isLoading={upload.isPending}
        />
      )}
    </Banner>
  );
}
