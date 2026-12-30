import type { Attachment } from '../api/generated/model';
import { fileKind } from './file-kind';
import { contentAddress } from './files-query';

export interface LightboxImage {
  id: number;
  src: string;
  alt: string;
  caption: string;
}

export interface HeroLightboxState {
  media: LightboxImage[];
  initialIndex: number;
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

/**
 * Builds the full-resolution Lightbox gallery and initial slide index for an item or location's
 * primary hero photo, falling back to the primary image ID alone if `files` does not contain it.
 */
export function heroLightboxState(
  primaryImageId: number,
  recordName: string,
  files: readonly Attachment[],
): HeroLightboxState {
  const images = lightboxImages(files);
  const matchIndex = images.findIndex(({ id }) => id === primaryImageId);
  if (matchIndex !== -1) {
    return {
      media: images,
      initialIndex: matchIndex,
    };
  }
  return { media: [namedSlide(primaryImageId, recordName)], initialIndex: 0 };
}

/**
 * Slides of an item's pictures in the order of `imageIds`. A picture that `files` does not hold is
 * named after the record.
 */
export function pictureSlides(
  imageIds: readonly number[],
  recordName: string,
  files: readonly Attachment[],
): LightboxImage[] {
  const images = new Map(lightboxImages(files).map((image) => [image.id, image]));
  return imageIds.map((id) => images.get(id) ?? namedSlide(id, recordName));
}

/** Where the picture `id` is among the slides, or the first slide when it is gone. */
export function slideIndex(media: readonly LightboxImage[], id: number): number {
  return Math.max(
    media.findIndex((image) => image.id === id),
    0,
  );
}

function namedSlide(id: number, name: string): LightboxImage {
  return { id, src: contentAddress(id), alt: name, caption: name };
}
