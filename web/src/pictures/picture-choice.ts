import type { ItemPatch } from '../api/generated/model';

/**
 * What the form sends. An upload was chosen after any built-in picture, so while there is one the
 * built-in choice is not sent, and the item keeps the one it had.
 */
export function patchToSend(patch: ItemPatch, upload: File | null): ItemPatch {
  if (upload === null) {
    return patch;
  }
  const { picture: _replaced, ...rest } = patch;
  return rest;
}

export interface PictureChoice {
  /** The file to upload once the item is saved. */
  upload: File | null;
  /** The id of the chosen built-in picture, or empty for none. */
  picture: string;
  /** The item's `primary_image_id`, or `null` for an item without photos. */
  shownUploadId: number | null;
}

export type PicturePreview =
  | { kind: 'new-upload'; file: File }
  | { kind: 'built-in'; id: string }
  | { kind: 'uploaded'; attachmentId: number }
  /** No picture of its own: the one suggested by the name, if any. */
  | { kind: 'suggested' };

/** What the item will show once the form is saved. A photo wins over a built-in picture. */
export function picturePreview({ upload, picture, shownUploadId }: PictureChoice): PicturePreview {
  if (upload !== null) {
    return { kind: 'new-upload', file: upload };
  }
  if (shownUploadId !== null) {
    return { kind: 'uploaded', attachmentId: shownUploadId };
  }
  return picture === '' ? { kind: 'suggested' } : { kind: 'built-in', id: picture };
}
