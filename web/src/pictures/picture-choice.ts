import type { ItemPatch } from '../api/generated/model';

/**
 * What the form sends. An upload was chosen after any built-in picture, and replaces it once it is
 * set, so the built-in one is not sent: it stays as it was if the upload fails.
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
  /** `picture` as it was when the form opened. */
  openedPicture: string;
  /** The item's `primary_image_id`, which is `null` while it has a built-in picture. */
  shownUploadId: number | null;
  /** The item's oldest image, `null` for none, or `undefined` while it is not known. */
  oldestUploadId: number | null | undefined;
}

export type PicturePreview =
  | { kind: 'new-upload'; file: File }
  | { kind: 'built-in'; id: string }
  | { kind: 'uploaded'; attachmentId: number }
  /** No picture of its own: the one suggested by the name, if any. */
  | { kind: 'suggested' }
  | { kind: 'pending' };

/** What the item will show once the form is saved. */
export function picturePreview(choice: PictureChoice): PicturePreview {
  const { upload, picture, openedPicture, shownUploadId, oldestUploadId } = choice;
  if (upload !== null) {
    return { kind: 'new-upload', file: upload };
  }
  if (picture !== '') {
    return { kind: 'built-in', id: picture };
  }
  // Without the built-in picture it had, the server shows the oldest image.
  const attachmentId = openedPicture === '' ? shownUploadId : oldestUploadId;
  if (attachmentId === undefined) {
    return { kind: 'pending' };
  }
  return attachmentId === null ? { kind: 'suggested' } : { kind: 'uploaded', attachmentId };
}
