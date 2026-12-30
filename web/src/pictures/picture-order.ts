/** A picture in the item form: one the item has, or a file to upload when it is saved. */
export type Picture = { key: number; file?: never } | { key: string; file: File };

/** At most this many ids can be put in order. */
export const MAX_ORDERED = 1000;

export function savedPictures(ids: number[]): Picture[] {
  return ids.map((key) => ({ key }));
}

/** The list with these files after the others. */
export function withFiles(pictures: Picture[], files: File[]): Picture[] {
  const taken = pictures.map(({ key }) => (typeof key === 'string' ? Number(key.slice(4)) : 0));
  const next = Math.max(0, ...taken) + 1;
  return [...pictures, ...files.map((file, index) => ({ key: `new-${next + index}`, file }))];
}

/** The list with one picture at another place. */
export function movedPicture(pictures: Picture[], key: string | number, to: number): Picture[] {
  const moved = pictures.find((picture) => picture.key === key);
  return moved === undefined
    ? pictures
    : pictures.filter((picture) => picture !== moved).toSpliced(to, 0, moved);
}

/** Whether saving has something to do: a new file, or saved pictures in another order. */
export function picturesChanged(pictures: Picture[], openedIds: number[]): boolean {
  return (
    pictures.length !== openedIds.length ||
    pictures.some(({ key }, index) => key !== openedIds[index])
  );
}

/**
 * The order to send once the files are uploaded, or nothing when the server has it already.
 * `uploaded` gives the attachment id of each new picture that was uploaded, and `serverIds` the
 * item's pictures as the server has them now. Pictures that are not among those are left out.
 */
export function orderToSend(
  pictures: Picture[],
  uploaded: ReadonlyMap<string, number>,
  serverIds: number[],
): number[] | undefined {
  const known = new Set(serverIds);
  const order = pictures
    .map(({ key }) => (typeof key === 'number' ? key : uploaded.get(key)))
    .filter((id): id is number => id !== undefined && known.has(id))
    .slice(0, MAX_ORDERED);
  return order.every((id, index) => id === serverIds[index]) ? undefined : order;
}
