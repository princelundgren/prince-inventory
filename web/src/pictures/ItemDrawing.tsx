import { Center } from '@astryxdesign/core/Center';
import { DRAWING_TILE } from './drawing-tile';

/** An item's drawing on its page, empty while it is not known yet. It opens no larger view. */
export function ItemDrawing({ url }: { url: string | undefined }) {
  return (
    <Center width="100%" height={240}>
      {url !== undefined && <img src={url} alt="" width={240} height={240} decoding="async" style={DRAWING_TILE} />}
    </Center>
  );
}
