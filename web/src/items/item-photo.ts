import type { Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import type { Saved } from '../pages/FormPage';

/** The history state of an item's page whose photo was not uploaded. */
interface PhotoFailed {
  photoFailure: string;
}

/** Uploads a saved item's photo. The item is kept when that fails, and its page says so. */
export async function addPhoto(item: Item, photo: File): Promise<Saved> {
  const address = `/items/${item.id}`;
  try {
    await uploadFiles('item', item.id, [photo]);
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    return {
      address,
      state: { photoFailure: reason } satisfies PhotoFailed,
      problem: `${item.name} was saved, but its photo was not added: ${reason}`,
    };
  }
  return { address };
}

/** Why the photo was not added, if the history state says so. */
export function photoFailure(state: unknown): string | undefined {
  const reason = (state as Partial<PhotoFailed> | null)?.photoFailure;
  return typeof reason === 'string' ? reason : undefined;
}
