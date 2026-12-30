import type { CSSProperties } from 'react';

/** Behind a drawing, whose dark parts would vanish on a dark page. */
export const DRAWING_TILE: CSSProperties = {
  backgroundColor: 'light-dark(transparent, #6f6e77)',
  borderRadius: '15.625%',
};
