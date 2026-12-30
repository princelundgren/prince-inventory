import { Banner } from '@astryxdesign/core/Banner';
import { FileInput } from '@astryxdesign/core/FileInput';
import { useAnnounce } from '@astryxdesign/core/hooks';
import type { Item } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { IMAGE_TYPES } from '../files/file-kind';
import { uploadFiles } from '../files/upload-files';
import type { PictureFailure } from './item-picture';

interface PictureRetryProps {
  item: Item;
  failure: PictureFailure;
}

/**
 * Says that the item was saved without all of its pictures, and takes the images again. The page is
 * to drop it once the item's pictures change.
 */
export function PictureRetry({ item, failure }: PictureRetryProps) {
  const { reason } = failure;
  const announce = useAnnounce();
  const upload = useWrite(
    (files: File[]) => uploadFiles('item', item.id, files),
    () => announce('Added the pictures'),
  );
  return (
    <Banner
      status="error"
      title="The item was saved, but not all its pictures were added"
      description={reason}
      collapsible={false}
    >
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
    </Banner>
  );
}
