import { afterEach, expect, test, vi } from 'vitest';
import type { Attachment } from '../api/generated/model';
import { registerAttachmentUrlResolver } from './files-query';
import { heroLightboxState, pictureSlides, slideIndex } from './lightbox-media';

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

test('builds full-resolution Lightbox slides for inline images and selects the primary image', () => {
  const files: Attachment[] = [
    attachment({ id: 1, filename: 'manual.pdf', mime_type: 'application/pdf' }),
    attachment({ id: 2, filename: 'front.png', mime_type: 'image/png' }),
    attachment({ id: 3, filename: 'side.webp', mime_type: 'image/webp' }),
    attachment({ id: 4, filename: 'notes.txt', mime_type: 'text/plain' }),
  ];

  expect(heroLightboxState(3, 'Cordless Drill', files)).toEqual({
    media: [
      { id: 2, src: '/api/v1/attachments/2/content', alt: 'front.png', caption: 'front.png' },
      { id: 3, src: '/api/v1/attachments/3/content', alt: 'side.webp', caption: 'side.webp' },
    ],
    initialIndex: 1,
  });
});

test('falls back to the primary image ID when files do not include it', () => {
  expect(heroLightboxState(9, 'Workbench', [])).toEqual({
    media: [
      { id: 9, src: '/api/v1/attachments/9/content', alt: 'Workbench', caption: 'Workbench' },
    ],
    initialIndex: 0,
  });
});

test('puts an item’s slides in picture order and names one that files lack after the item', () => {
  const files = [
    attachment({ id: 2, filename: 'front.png', mime_type: 'image/png' }),
    attachment({ id: 3, filename: 'side.webp', mime_type: 'image/webp' }),
  ];

  expect(pictureSlides([3, 9, 2], 'Drill', files).map(({ id, alt }) => [id, alt])).toEqual([
    [3, 'side.webp'],
    [9, 'Drill'],
    [2, 'front.png'],
  ]);
});

test('shows the picked picture, and the first once it is gone', () => {
  const slides = pictureSlides([3, 9, 2], 'Drill', []);

  expect(slideIndex(slides, 2)).toBe(2);
  expect(slideIndex(slides, 7)).toBe(0);
});

test('uses in-memory attachment URLs in demo mode', () => {
  vi.stubEnv('VITE_DEMO', '1');
  registerAttachmentUrlResolver((id) => `blob:demo-${id}`);

  const state = heroLightboxState(5, 'Cordless Drill', [
    attachment({ id: 5, filename: 'drill.png', mime_type: 'image/png' }),
  ]);
  expect(state.media[0]?.src).toBe('blob:demo-5');
});
