import { Button } from '@astryxdesign/core/Button';
import { FileInput } from '@astryxdesign/core/FileInput';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { Icon } from '@astryxdesign/core/Icon';
import { VStack } from '@astryxdesign/core/VStack';
import { useCallback, useEffect, useRef } from 'react';
import type { Attachment, EntityType } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { PlusIcon } from '../icons';
import { DropHighlight } from './DropHighlight';
import { handleFilePaste } from './paste-files';
import { uploadFiles } from './upload-files';
import { usePageDrop } from './use-page-drop';

interface FileUploadProps {
  entityType: EntityType;
  id: number;
  /** Shows a square button of this side in place of the dropzone. */
  tileSize?: string;
  /** Called with the new files, before the record's files are read again. */
  onAdded?: (added: Attachment[]) => void;
}

/**
 * Attaches files to a record as soon as they are chosen, pasted on the window or dropped anywhere
 * in the main content while mounted, and finishes the upload even if the page is left meanwhile.
 * One per page: each would highlight a drag, but only one takes a drop outside their dropzones.
 */
export function FileUpload({ entityType, id, tileSize, onAdded }: FileUploadProps) {
  const announce = useAnnounce();
  const inFlight = useRef(false);
  const root = useRef<HTMLDivElement>(null);
  const picker = useRef<HTMLInputElement>(null);
  const upload = useWrite(
    async (files: File[]) => {
      // Its own listener, since the upload goes on after this component is gone.
      const stopAsking = new AbortController();
      window.addEventListener('beforeunload', (event) => event.preventDefault(), {
        signal: stopAsking.signal,
      });
      try {
        return await uploadFiles(entityType, id, files);
      } finally {
        stopAsking.abort();
        inFlight.current = false;
      }
    },
    (added) => {
      announce(added.length === 1 ? 'Added 1 file' : `Added ${added.length} files`);
      onAdded?.(added);
    },
  );

  const startUpload = useCallback(
    (files: File[]) => {
      if (files.length === 0 || inFlight.current) {
        return;
      }
      inFlight.current = true;
      upload.mutate(files);
    },
    [upload.mutate],
  );

  useEffect(() => {
    const onPaste = (event: ClipboardEvent) => {
      handleFilePaste(event, inFlight.current, startUpload);
    };
    window.addEventListener('paste', onPaste);
    return () => window.removeEventListener('paste', onPaste);
  }, [startUpload]);

  const dropBox = usePageDrop(root, inFlight, startUpload);

  return (
    <VStack ref={root} width={tileSize ? undefined : '100%'} maxWidth={400}>
      {tileSize ? (
        <>
          <input
            ref={picker}
            type="file"
            multiple
            hidden
            onChange={(event) => {
              startUpload(Array.from(event.target.files ?? []));
              event.target.value = '';
            }}
          />
          <Button
            label="Add files"
            tooltip="Add files"
            icon={<Icon icon={PlusIcon} />}
            isIconOnly
            isLoading={upload.isPending}
            onClick={() => picker.current?.click()}
            style={{
              width: tileSize,
              height: tileSize,
              border: 'var(--border-width) dashed var(--color-border)',
            }}
          />
        </>
      ) : (
        <FileInput
          label="Add files"
          isLabelHidden
          placeholder="Drop, paste or choose files"
          mode="dropzone"
          isMultiple
          width="100%"
          // One row: the dropzone's own tall layout outweighs a record's content.
          controlStyle={{ flexDirection: 'row', paddingBlock: 'var(--spacing-2)' }}
          value={upload.isPending ? upload.variables : []}
          onChange={(files) => startUpload([files ?? []].flat())}
          isLoading={upload.isPending}
        />
      )}
      {dropBox && <DropHighlight box={dropBox} />}
    </VStack>
  );
}
