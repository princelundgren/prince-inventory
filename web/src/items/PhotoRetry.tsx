import { Banner } from '@astryxdesign/core/Banner';
import { FileInput } from '@astryxdesign/core/FileInput';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { useWrite } from '../api/use-write';
import { IMAGE_TYPES } from '../files/file-kind';
import { uploadFiles } from '../files/upload-files';

interface PhotoRetryProps {
  itemId: number;
  /** Why the upload failed. */
  reason: string;
}

/**
 * Says that the item was saved without its photo, and takes the photo again. The page is to drop
 * it once the item has a photo.
 */
export function PhotoRetry({ itemId, reason }: PhotoRetryProps) {
  const announce = useAnnounce();
  const upload = useWrite(
    (photo: File) => uploadFiles('item', itemId, [photo]),
    () => announce('Added the photo'),
  );
  return (
    <Banner
      status="error"
      title="The item was saved, but its photo was not added"
      description={reason}
      collapsible={false}
    >
      <FileInput
        label="Add the photo again"
        placeholder="Take or choose a photo"
        accept={IMAGE_TYPES.join(',')}
        value={upload.isPending ? upload.variables : null}
        onChange={(files) => {
          const [photo] = [files ?? []].flat();
          if (photo !== undefined && !upload.isPending) {
            upload.mutate(photo);
          }
        }}
        isLoading={upload.isPending}
      />
    </Banner>
  );
}
