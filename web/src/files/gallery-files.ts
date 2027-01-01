import type { Attachment } from '../api/generated/model';
import { MAX_ORDERED } from '../pictures/picture-order';
import { fileKind } from './file-kind';

const isImage = ({ mime_type }: Attachment) => fileKind(mime_type) === 'image';

/**
 * The order of a record's gallery: its pictures, then its other files. `imageIds` is an item's
 * picture order; without it, as for a location, the images keep the order of `files`. An image
 * that `imageIds` leaves out comes before the files that are no images.
 */
export function galleryFiles(files: readonly Attachment[], imageIds?: readonly number[]): Attachment[] {
  const byId = new Map(files.map((file) => [file.id, file]));
  const ordered = new Set((imageIds ?? []).flatMap((id) => byId.get(id) ?? []));
  const rest = files.filter((file) => !ordered.has(file));
  return [...ordered, ...rest.filter(isImage), ...rest.filter((file) => !isImage(file))];
}

/**
 * The picture order to send so that the image `id` is the item's cover, or nothing when it is the
 * cover already or is not among the item's pictures.
 */
export function coverOrder(id: number, imageIds: readonly number[]): number[] | undefined {
  if (imageIds[0] === id || !imageIds.includes(id)) {
    return undefined;
  }
  return [id, ...imageIds.filter((other) => other !== id)].slice(0, MAX_ORDERED);
}

/** A short name of the kind of file, such as `PDF`, taken from the file's name. */
export function typeText({ filename, mime_type }: Attachment): string {
  if (fileKind(mime_type) === 'pdf') {
    return 'PDF';
  }
  return /\.([a-z0-9]{1,5})$/i.exec(filename)?.[1]?.toUpperCase() ?? 'File';
}
