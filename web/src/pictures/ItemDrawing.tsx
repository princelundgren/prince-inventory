import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Center } from '@astryxdesign/core/Center';
import { DRAWING_TILE } from './drawing-tile';

/** An item's drawing as the gallery's preview, empty while it is not known yet. It opens no larger view. */
export function ItemDrawing({ url }: { url: string | undefined }) {
  return (
    <AspectRatio
      ratio={1}
      style={{
        backgroundColor: 'var(--color-background-muted)',
        borderRadius: 'var(--radius-container)',
      }}
    >
      <Center width="100%" height="100%">
        {url !== undefined && (
          <img src={url} alt="" decoding="async" style={{ width: '60%', height: '60%', ...DRAWING_TILE }} />
        )}
      </Center>
    </AspectRatio>
  );
}
