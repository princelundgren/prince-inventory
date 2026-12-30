import { useQuery } from '@tanstack/react-query';
import { drawingUrl, picturesQuery } from './pictures';

/**
 * The drawing for a picture id. The library is read only for an id. `isPending` says that it is
 * not known yet whether there is a drawing; an id the library lacks has none.
 */
export function useDrawing(pictureId: string | null) {
  const library = useQuery({ ...picturesQuery, enabled: pictureId !== null });
  const picture = library.data?.find(({ id }) => id === pictureId);
  return {
    name: picture?.name,
    url: picture === undefined ? undefined : drawingUrl(picture),
    isPending: pictureId !== null && library.isPending,
  };
}
