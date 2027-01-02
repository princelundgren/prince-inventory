export type FileKind = 'image' | 'pdf' | 'text' | 'other';

/** The images that the server lets a browser show. */
export const IMAGE_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif'];

/** How the server sends a file with this media type: as an image, a PDF, plain text or a download. */
export function fileKind(mimeType: string): FileKind {
  const essence = mimeType.replace(/;.*/s, '').trim().toLowerCase();
  if (IMAGE_TYPES.includes(essence)) {
    return 'image';
  }
  if (essence === 'application/pdf') {
    return 'pdf';
  }
  return essence === 'text/plain' ? 'text' : 'other';
}

const UNITS = ['byte', 'kilobyte', 'megabyte', 'gigabyte'];

export function sizeText(bytes: number): string {
  let step = 0;
  while (step < UNITS.length - 1 && Math.round((bytes / 1000 ** step) * 10) / 10 >= 1000) {
    step += 1;
  }
  const format = {
    style: 'unit',
    unit: UNITS[step],
    unitDisplay: step === 0 ? 'long' : 'short',
    maximumFractionDigits: 1,
  } as const;
  return new Intl.NumberFormat('en', format).format(bytes / 1000 ** step);
}
