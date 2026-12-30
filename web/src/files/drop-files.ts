/** Whether a drag holds files. A drag of an image of the page does too in some browsers. */
export function carriesFiles(data: { readonly types: ArrayLike<string> } | null): boolean {
  return data !== null && Array.from(data.types).includes('Files');
}

export interface DragState {
  hasFiles: boolean;
  /** Whether it started in this page, so that its files are there already. */
  isFromPage: boolean;
  isInArea: boolean;
  isDialogOpen: boolean;
  isUploading: boolean;
}

/**
 * What the page does with a drag of files: `take` it, `refuse` it so that the browser does not
 * open the files instead, or `ignore` it and leave it to the browser.
 */
export function dragVerdict(drag: DragState): 'take' | 'refuse' | 'ignore' {
  if (!drag.hasFiles || drag.isFromPage || !drag.isInArea || drag.isDialogOpen) {
    return 'ignore';
  }
  return drag.isUploading ? 'refuse' : 'take';
}

/**
 * Whether a `dragleave` ends the drag over the window, by leaving it or by being cancelled. Other
 * leaves name the element entered, where the next `dragover` decides.
 */
export function hasLeftWindow(relatedTarget: EventTarget | null): boolean {
  return relatedTarget === null;
}

export interface Box {
  top: number;
  left: number;
  width: number;
  height: number;
}

/** The part of an area that is on screen below the top bar. */
export function visibleBox(area: Box, viewportHeight: number, topBarBottom: number): Box {
  const top = Math.max(area.top, topBarBottom, 0);
  const bottom = Math.min(area.top + area.height, viewportHeight);
  return { top, left: area.left, width: area.width, height: Math.max(bottom - top, 0) };
}

export function isSameBox(a: Box | null, b: Box): boolean {
  return (
    a !== null &&
    a.top === b.top &&
    a.left === b.left &&
    a.width === b.width &&
    a.height === b.height
  );
}
