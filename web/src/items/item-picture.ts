import type { Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import type { Saved } from '../pages/FormPage';
import type { Picture } from '../pictures/picture-order';

/** The history state of an item's page whose pictures were not all saved. */
interface PictureFailed {
  pictureFailure: PictureFailure;
}

export interface PictureFailure {
  reason: string;
  /** What `shownPicture` gave for the item when it failed. */
  shown: string;
}

/** Changes when the item comes to have other pictures. */
export function shownPicture({ picture, image_ids }: Item): string {
  return `${picture}/${image_ids.join()}`;
}

/**
 * Uploads the form's new pictures to a saved item, one after the other. The item is kept when one
 * fails, and its page says so. `onUpdated` gets the item as the server now has it.
 */
export async function savePictures(
  item: Item,
  pictures: Picture[],
  onUpdated: (updated: Item) => void,
): Promise<Saved> {
  const address = `/items/${item.id}`;
  const files = pictures.filter((picture) => picture.file !== undefined);
  const uploaded: number[] = [];
  let reason: string | undefined;
  for (const [index, { file }] of files.entries()) {
    try {
      const [attachment] = await uploadFiles('item', item.id, [file]);
      uploaded.push(attachment.id);
    } catch (error) {
      const rest = files.slice(index + 1).map((picture) => picture.file.name);
      reason = `${reasonOf(error)}${rest.length === 0 ? '' : `. Not sent: ${rest.join(', ')}`}`;
      break;
    }
  }
  const serverIds = [...item.image_ids, ...uploaded];
  const current: Item = { ...item, image_ids: serverIds, primary_image_id: serverIds[0] ?? null };
  onUpdated(current);
  if (reason === undefined) {
    return { address };
  }
  const failure: PictureFailure = { reason, shown: shownPicture(current) };
  return {
    address,
    state: { pictureFailure: failure } satisfies PictureFailed,
    problem: `${item.name} was saved, but not all its pictures were added: ${reason}`,
  };
}

function reasonOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Why the pictures were not saved, if the history state says so. */
export function pictureFailure(state: unknown): PictureFailure | undefined {
  const failure = (state as Partial<PictureFailed> | null)?.pictureFailure;
  return typeof failure?.reason === 'string' && typeof failure.shown === 'string'
    ? failure
    : undefined;
}
