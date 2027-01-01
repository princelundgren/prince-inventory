import { expect, test } from 'vitest';
import type { Attachment } from '../api/generated/model';
import { coverOrder, galleryFiles, typeText } from './gallery-files';

function file(id: number, filename: string, mime_type: string): Attachment {
  return {
    id,
    filename,
    mime_type,
    entity_type: 'item',
    entity_id: 1,
    sha256: '0'.repeat(64),
    size_bytes: 1,
    created_at: '2026-01-01T00:00:00Z',
  };
}

const manual = file(1, 'manual.pdf', 'application/pdf');
const front = file(2, 'front.png', 'image/png');
const side = file(3, 'side.webp', 'image/webp');
const drawing = file(4, 'dims.svg', 'image/svg+xml');

const ids = (files: Attachment[]) => files.map(({ id }) => id);

test('puts the pictures first, in the item’s picture order, and other files after them', () => {
  expect(ids(galleryFiles([manual, front, side, drawing], [3, 2]))).toEqual([3, 2, 1, 4]);
});

test('without a picture order keeps the images oldest first, before the other files', () => {
  expect(ids(galleryFiles([manual, front, drawing, side]))).toEqual([2, 3, 1, 4]);
});

test('skips an ordered picture that is not in the list, and keeps one the order leaves out', () => {
  expect(ids(galleryFiles([manual, front, side], [9, 3]))).toEqual([3, 2, 1]);
});

test('makes a later picture the cover, and offers nothing for the cover or another file', () => {
  expect(coverOrder(3, [2, 3, 5])).toEqual([3, 2, 5]);
  expect(coverOrder(2, [2, 3])).toBeUndefined();
  expect(coverOrder(1, [2, 3])).toBeUndefined();
});

test('sends at most 1000 ids as a picture order', () => {
  const many = Array.from({ length: 1001 }, (_, index) => index + 1);
  const order = coverOrder(1001, many);
  expect(order).toHaveLength(1000);
  expect(order?.[0]).toBe(1001);
});

test('names the kind of a file after its extension, or as a file', () => {
  expect(typeText(manual)).toBe('PDF');
  expect(typeText(file(7, 'manual', 'application/pdf'))).toBe('PDF');
  expect(typeText(drawing)).toBe('SVG');
  expect(typeText(file(5, 'README', 'text/plain'))).toBe('File');
  expect(typeText(file(6, 'a.backupcopy', 'application/octet-stream'))).toBe('File');
});
