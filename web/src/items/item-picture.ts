import { patchItem } from '../api/generated/client';
import type { Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import type { Saved } from '../pages/FormPage';
import { MAX_ORDERED, orderToSend, type Picture } from '../pictures/picture-order';

/** The history state of an item's page whose pictures were not all saved. */
interface PictureFailed {
  pictureFailure: PictureFailure;
}

export interface PictureFailure {
  reason: string;
  /** What `shownPicture` gave for the item when it failed. */
  shown: string;
  /** Whether a file that was not uploaded was to be the first picture. */
  isFirst: boolean;
  /** The order that was not saved, when every file was uploaded. */
  order?: number[];
}

/** Changes when the item comes to have other pictures, or another order of them. */
export function shownPicture({ picture, image_ids }: Item): string {
  return `${picture}/${image_ids.join()}`;
}

/** Uploads images to an item, and puts them first among its pictures if asked to. */
export async function uploadPictures(item: Item, files: File[], isFirst: boolean): Promise<void> {
  const ids = (await uploadFiles('item', item.id, files)).map(({ id }) => id);
  if (isFirst) {
    await patchItem(item.id, {
      picture_attachment_ids: [...ids, ...item.image_ids].slice(0, MAX_ORDERED),
    });
  }
}

/**
 * Saves the form's pictures for a saved item: uploads the new files one after the other, then sends
 * the order if the server does not have it. The item is kept when either fails, and its page says
 * so. `onUpdated` gets the item as the server now has it.
 */
export async function savePictures(
  item: Item,
  pictures: Picture[],
  onUpdated: (updated: Item) => void,
): Promise<Saved> {
  const address = `/items/${item.id}`;
  const files = pictures.filter((picture) => picture.file !== undefined);
  const uploaded = new Map<string, number>();
  let reason: string | undefined;
  for (const [index, { key, file }] of files.entries()) {
    try {
      const [attachment] = await uploadFiles('item', item.id, [file]);
      uploaded.set(key, attachment.id);
    } catch (error) {
      const rest = files.slice(index + 1).map((picture) => picture.file.name);
      reason = `${reasonOf(error)}${rest.length === 0 ? '' : `. Not sent: ${rest.join(', ')}`}`;
      break;
    }
  }
  const serverIds = [...item.image_ids, ...uploaded.values()];
  let current: Item = { ...item, image_ids: serverIds, primary_image_id: serverIds[0] ?? null };
  const order = orderToSend(pictures, uploaded, serverIds);
  let unsavedOrder: number[] | undefined;
  if (order !== undefined) {
    try {
      current = await patchItem(item.id, { picture_attachment_ids: order });
    } catch (error) {
      if (reason === undefined) {
        reason = reasonOf(error);
        unsavedOrder = order;
      } else {
        reason = `${reason}. The order of its pictures was not saved: ${reasonOf(error)}`;
      }
    }
  }
  onUpdated(current);
  if (reason === undefined) {
    return { address };
  }
  const first = pictures[0];
  const failure: PictureFailure = {
    reason,
    shown: shownPicture(current),
    isFirst: first?.file !== undefined && !uploaded.has(first.key),
    order: unsavedOrder,
  };
  const what = unsavedOrder ? 'the order of its pictures was not' : 'not all its pictures were added';
  return {
    address,
    state: { pictureFailure: failure } satisfies PictureFailed,
    problem: `${item.name} was saved, but ${what}: ${reason}`,
  };
}

function reasonOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Why the pictures were not saved, if the history state says so. */
export function pictureFailure(state: unknown): PictureFailure | undefined {
  const failure = (state as Partial<PictureFailed> | null)?.pictureFailure;
  return typeof failure?.reason === 'string' &&
    typeof failure.shown === 'string' &&
    typeof failure.isFirst === 'boolean' &&
    (failure.order === undefined || Array.isArray(failure.order))
    ? failure
    : undefined;
}
