/** A picture in the item form: one the item has, or a file to upload when it is saved. */
export type Picture = { key: number; file?: never } | { key: string; file: File };

export function savedPictures(ids: number[]): Picture[] {
  return ids.map((key) => ({ key }));
}

/** The list with these files after the others. */
export function withFiles(pictures: Picture[], files: File[]): Picture[] {
  const taken = pictures.map(({ key }) => (typeof key === 'string' ? Number(key.slice(4)) : 0));
  const next = Math.max(0, ...taken) + 1;
  return [...pictures, ...files.map((file, index) => ({ key: `new-${next + index}`, file }))];
}

/** Whether saving has something to do: a new file. */
export function picturesChanged(pictures: Picture[], openedIds: number[]): boolean {
  return (
    pictures.length !== openedIds.length ||
    pictures.some(({ key }, index) => key !== openedIds[index])
  );
}
