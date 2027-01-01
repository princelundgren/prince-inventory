import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { HStack } from '@astryxdesign/core/HStack';
import { Layout, LayoutContent } from '@astryxdesign/core/Layout';
import { List, ListItem } from '@astryxdesign/core/List';
import { Text } from '@astryxdesign/core/Text';
import { Timestamp } from '@astryxdesign/core/Timestamp';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef } from 'react';
import type { Attachment } from '../api/generated/model';
import { useFocusIfRemoved } from '../pages/use-focus-if-lost';
import { sizeText } from './file-kind';
import { FileButtons } from './FileButtons';

interface AllFilesDialogProps {
  isOpen: boolean;
  onClose: () => void;
  files: Attachment[];
  onDelete: (file: Attachment) => void;
}

/** Every file of a record with its size and date, to open, download or delete. */
export function AllFilesDialog({ isOpen, onClose, files, onDelete }: AllFilesDialogProps) {
  const list = useRef<HTMLDivElement>(null);
  useFocusIfRemoved(list, list);

  return (
    <Dialog isOpen={isOpen} onOpenChange={onClose} width={560}>
      <Layout
        header={<DialogHeader title="All files" onOpenChange={onClose} />}
        content={
          <LayoutContent>
            <VStack ref={list} tabIndex={-1}>
              <List hasDividers>
                {files.map((file) => (
                  <ListItem
                    key={file.id}
                    label={<Text style={{ overflowWrap: 'anywhere' }}>{file.filename}</Text>}
                    description={
                      <VStack gap={2}>
                        <Text type="supporting">
                          {sizeText(file.size_bytes)} · added{' '}
                          <Timestamp value={file.created_at} format="date" />
                        </Text>
                        <HStack gap={2} wrap="wrap">
                          <FileButtons file={file} />
                          <Button
                            label={`Delete ${file.filename}`}
                            size="sm"
                            variant="ghost"
                            onClick={() => onDelete(file)}
                          >
                            Delete
                          </Button>
                        </HStack>
                      </VStack>
                    }
                  />
                ))}
              </List>
            </VStack>
          </LayoutContent>
        }
      />
    </Dialog>
  );
}
