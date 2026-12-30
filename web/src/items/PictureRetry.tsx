import { Banner } from '@astryxdesign/core/Banner';
import { FileInput } from '@astryxdesign/core/FileInput';
import { useAnnounce } from '@astryxdesign/core/hooks';
import type { Item } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { IMAGE_TYPES } from '../files/file-kind';
import { setUploadedPicture } from './item-picture';

interface PictureRetryProps {
  item: Item;
  /** Why the upload failed. */
  reason: string;
}

/**
 * Says that the item was saved without its new picture, and takes the image again. The page is to
 * drop it once the item shows another picture.
 */
export function PictureRetry({ item, reason }: PictureRetryProps) {
  const announce = useAnnounce();
  const upload = useWrite(
    (file: File) => setUploadedPicture(item, file),
    () => announce('Set the picture'),
  );
  return (
    <Banner
      status="error"
      title="The item was saved, but its picture was not set"
      description={reason}
      collapsible={false}
    >
      <FileInput
        mode="dropzone"
        label="Upload the picture again"
        placeholder="Drop an image here, or click to choose"
        accept={IMAGE_TYPES.join(',')}
        value={upload.isPending ? upload.variables : null}
        onChange={(files) => {
          const [file] = [files ?? []].flat();
          if (file !== undefined && !upload.isPending) {
            upload.mutate(file);
          }
        }}
        isLoading={upload.isPending}
      />
    </Banner>
  );
}
