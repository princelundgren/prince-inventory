import { FileInput } from '@astryxdesign/core/FileInput';
import { useAnnounce } from '@astryxdesign/core/hooks';
import type { EntityType } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { uploadFiles } from './upload-files';

interface FileUploadProps {
  entityType: EntityType;
  id: number;
}

/** Attaches files to a record as soon as they are chosen, also when its page is left meanwhile. */
export function FileUpload({ entityType, id }: FileUploadProps) {
  const announce = useAnnounce();
  const upload = useWrite(
    async (files: File[]) => {
      // Its own listener, since the upload goes on after this component is gone.
      const stopAsking = new AbortController();
      window.addEventListener('beforeunload', (event) => event.preventDefault(), {
        signal: stopAsking.signal,
      });
      try {
        await uploadFiles(entityType, id, files);
      } finally {
        stopAsking.abort();
      }
      return files.length;
    },
    (count) => announce(count === 1 ? 'Added 1 file' : `Added ${count} files`),
  );

  return (
    <FileInput
      label="Add files"
      isMultiple
      width="100%"
      value={upload.isPending ? upload.variables : []}
      onChange={(files) => {
        const chosen = [files ?? []].flat();
        if (chosen.length > 0 && !upload.isPending) {
          upload.mutate(chosen);
        }
      }}
      isLoading={upload.isPending}
    />
  );
}
