import { useQuery } from '@tanstack/react-query';
import { drawingUrl, picturesQuery, suggestPicture } from './pictures';

/**
 * The drawing for a picture id, or, with no id, the one suggested for the item's name. The library
 * is read only for one of the two. `isPending` says that it is not known yet whether the id has a
 * drawing; an id the library lacks has none.
 */
export function useDrawing(pictureId: string | null, itemName?: string) {
  const library = useQuery({
    ...picturesQuery,
    enabled: pictureId !== null || itemName !== undefined,
  });
  const picture =
    pictureId === null && itemName !== undefined
      ? suggestPicture(library.data ?? [], itemName)
      : library.data?.find(({ id }) => id === pictureId);
  return {
    name: picture?.name,
    url: picture === undefined ? undefined : drawingUrl(picture),
    isPending: pictureId !== null && library.isPending,
  };
}
