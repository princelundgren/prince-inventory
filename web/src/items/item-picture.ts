import { patchItem } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import type { Saved } from '../pages/FormPage';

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
 * Uploads an image to an item and makes it the item's picture. The upload stays among the item's
 * files when only the second step fails.
 */
export async function setUploadedPicture(itemId: number, file: File): Promise<Item> {
  const [attachment] = await uploadFiles('item', itemId, [file]);
  return patchItem(itemId, { picture_attachment_id: attachment.id });
}

/** As `setUploadedPicture`, for a saved form: the item is kept when it fails, and its page says so. */
export async function addPicture(
  item: Item,
  file: File,
  onUpdated: (updated: Item) => void,
): Promise<Saved> {
  const address = `/items/${item.id}`;
  try {
    onUpdated(await setUploadedPicture(item.id, file));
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
