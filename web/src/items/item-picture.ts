import { patchItem } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import type { Saved } from '../pages/FormPage';

/** The most pictures the API puts in order. */
const MAX_ORDERED_PICTURES = 1000;

/** The history state of an item's page whose uploaded picture was not set. */
interface PictureFailed {
  pictureFailure: PictureFailure;
}

export interface PictureFailure {
  reason: string;
  /** What `shownPicture` gave for the item when it failed. */
  shown: string;
}

/** Changes when the item comes to show another picture. */
export function shownPicture({ picture, primary_image_id }: Item): string {
  return `${picture}/${primary_image_id}`;
}

/**
 * Uploads an image to an item and puts it first among its pictures. The upload stays among the
 * item's files, after the others, when only the second step fails.
 */
export async function setUploadedPicture(item: Item, file: File): Promise<Item> {
  const [attachment] = await uploadFiles('item', item.id, [file]);
  const order = [attachment.id, ...item.image_ids].slice(0, MAX_ORDERED_PICTURES);
  return patchItem(item.id, { picture_attachment_ids: order });
}

/** As `setUploadedPicture`, for a saved form: the item is kept when it fails, and its page says so. */
export async function addPicture(
  item: Item,
  file: File,
  onUpdated: (updated: Item) => void,
): Promise<Saved> {
  const address = `/items/${item.id}`;
  try {
    onUpdated(await setUploadedPicture(item, file));
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    return {
      address,
      state: { pictureFailure: { reason, shown: shownPicture(item) } } satisfies PictureFailed,
      problem: `${item.name} was saved, but its picture was not set: ${reason}`,
    };
  }
  return { address };
}

/** Why the picture was not set, if the history state says so. */
export function pictureFailure(state: unknown): PictureFailure | undefined {
  const failure = (state as Partial<PictureFailed> | null)?.pictureFailure;
  return typeof failure?.reason === 'string' && typeof failure.shown === 'string'
    ? failure
    : undefined;
}
