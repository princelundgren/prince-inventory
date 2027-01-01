import type { Attachment } from '../api/generated/model';
import { fileKind } from './file-kind';
import { contentAddress } from './files-query';

export interface LightboxImage {
  id: number;
  src: string;
  alt: string;
  caption: string;
}

/** Full-resolution Lightbox slides for the inline-safe images in `files`. */
export function lightboxImages(files: readonly Attachment[]): LightboxImage[] {
  return files
    .filter(({ mime_type }) => fileKind(mime_type) === 'image')
    .map(({ id, filename }) => ({
      id,
      src: contentAddress(id),
      alt: filename,
      caption: filename,
    }));
}

/** Where the picture `id` is among the slides, or the first slide when it is gone. */
export function slideIndex(media: readonly LightboxImage[], id: number): number {
  return Math.max(
    media.findIndex((image) => image.id === id),
    0,
  );
}
