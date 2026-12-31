import { Button } from '@astryxdesign/core/Button';
import { DialogHeader } from '@astryxdesign/core/Dialog';
import { HStack } from '@astryxdesign/core/HStack';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import type { JoinLink } from '../api/generated/model';
import { qrPath } from '../items/label';
import { useCopy } from '../pages/use-copy';
import { joinUrl } from './join-link';

/** The content of a dialog that shows a join link, at the address the app is open at. */
export function ShownLink({ link, onClose }: { link: JoinLink; onClose: () => void }) {
  const url = joinUrl(window.location.origin, link.token);
  const { field, label, warning, copy } = useCopy(url);
  const { size, path } = qrPath(url);

  return (
    <Layout
      header={
        <DialogHeader
          title={`A link for ${link.person.name}`}
          subtitle="Send it, or let them scan it. It works once, for 24 hours, and is not shown again."
        />
      }
      content={
        <LayoutContent>
          <VStack gap={4}>
            <HStack hAlign="center">
              {/* Black on white in both themes, which is what cameras read best. */}
              <svg
                viewBox={`0 0 ${size} ${size}`}
                width={200}
                height={200}
                role="img"
                aria-label="QR code of the link"
              >
                <rect width={size} height={size} fill="#fff" />
                <path d={path} fill="#000" />
              </svg>
            </HStack>
            <TextInput
              ref={field}
              label="Link"
              isReadOnly
              autoComplete="off"
              width="100%"
              value={url}
              status={warning}
            />
          </VStack>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <HStack gap={2} hAlign="end">
            <Button label={label} onClick={() => void copy()} />
            <Button label="Done" variant="primary" onClick={onClose} />
          </HStack>
        </LayoutFooter>
      }
    />
  );
}
