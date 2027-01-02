import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { deleteAttachment } from '../api/generated/client';
import type { Attachment } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { fileKind } from './file-kind';
import { contentAddress } from './files-query';

/**
 * Opens an image, a PDF or plain text in a new tab, and downloads any file. Other types have no
 * Open, since the server sends them as downloads.
 */
export function FileButtons({ file: { id, filename, mime_type } }: { file: Attachment }) {
  // Plain anchors: the router's link would prepend `#` under hash routing.
  const address = contentAddress(id);
  // Spread, since `ButtonProps` does not type the anchor's `download`, which the link gets.
  const saveAs = { download: filename };
  return (
    <>
      {fileKind(mime_type) !== 'other' && (
        <Button
          label={`Open ${filename}`}
          size="sm"
          as="a"
          href={address}
          target="_blank"
          rel="noopener noreferrer"
        >
          Open
        </Button>
      )}
      <Button label={`Download ${filename}`} size="sm" as="a" href={address} {...saveAs}>
        Download
      </Button>
    </>
  );
}

interface DeleteFileDialogProps {
  /** The file asked about, or none while the dialog is closed. */
  file: Attachment | undefined;
  onClose: () => void;
}

/** Asks before deleting a file. It must stay mounted until the deletion is done. */
export function DeleteFileDialog({ file, onClose }: DeleteFileDialogProps) {
  const announce = useAnnounce();
  const remove = useWrite(
    async ({ id, filename }: Attachment) => {
      try {
        await deleteAttachment(id);
      } finally {
        onClose();
      }
      return filename;
    },
    (filename) => announce(`Deleted ${filename}`),
  );

  return (
    <AlertDialog
      isOpen={file !== undefined}
      onOpenChange={() => {
        if (!remove.isPending) {
          onClose();
        }
      }}
      title={`Delete ${file?.filename ?? 'file'}?`}
      description="This cannot be undone."
      actionLabel="Delete"
      isActionLoading={remove.isPending}
      onAction={() => file && remove.mutate(file)}
    />
  );
}
