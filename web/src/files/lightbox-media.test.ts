import { afterEach, expect, test, vi } from 'vitest';
import type { Attachment } from '../api/generated/model';
import { registerAttachmentUrlResolver } from './files-query';
import { lightboxImages, slideIndex } from './lightbox-media';

function attachment(overrides: Partial<Attachment> & Pick<Attachment, 'id' | 'filename' | 'mime_type'>): Attachment {
  return {
    entity_type: 'item',
    entity_id: 1,
    sha256: '0'.repeat(64),
    size_bytes: 1024,
    created_at: '2026-01-01T00:00:00Z',
    ...overrides,
  };
}

afterEach(() => {
  vi.unstubAllEnvs();
  registerAttachmentUrlResolver(null);
});

test('makes full-resolution slides of the inline images only', () => {
  const files: Attachment[] = [
    attachment({ id: 1, filename: 'manual.pdf', mime_type: 'application/pdf' }),
    attachment({ id: 2, filename: 'front.png', mime_type: 'image/png' }),
    attachment({ id: 3, filename: 'notes.txt', mime_type: 'text/plain' }),
  ];

  expect(lightboxImages(files)).toEqual([
    { id: 2, src: '/api/v1/attachments/2/content', alt: 'front.png', caption: 'front.png' },
  ]);
});

test('shows the picked picture, and the first once it is gone', () => {
  const slides = lightboxImages([
    attachment({ id: 3, filename: 'side.webp', mime_type: 'image/webp' }),
    attachment({ id: 2, filename: 'front.png', mime_type: 'image/png' }),
  ]);

  expect(slideIndex(slides, 2)).toBe(1);
  expect(slideIndex(slides, 7)).toBe(0);
});

test('uses in-memory attachment URLs in demo mode', () => {
  vi.stubEnv('VITE_DEMO', '1');
  registerAttachmentUrlResolver((id) => `blob:demo-${id}`);

  const slides = lightboxImages([
    attachment({ id: 5, filename: 'drill.png', mime_type: 'image/png' }),
  ]);
  expect(slides[0]?.src).toBe('blob:demo-5');
});
