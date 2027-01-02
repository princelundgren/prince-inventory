import { expect, test } from 'vitest';
import { fileKind, sizeText } from './file-kind';

test.each([
  ['image/png', 'image'],
  ['IMAGE/JPEG ; q=1', 'image'],
  ['image/svg+xml', 'other'],
  ['application/pdf', 'pdf'],
  ['Text/Plain; charset=latin1', 'text'],
  ['text/csv', 'other'],
  ['application/octet-stream', 'other'],
])('shows %s as %s', (mimeType, kind) => {
  expect(fileKind(mimeType)).toBe(kind);
});

test.each([
  [0, '0 bytes'],
  [999, '999 bytes'],
  [1000, '1 kB'],
  [999_949, '999.9 kB'],
  [999_950, '1 MB'],
  [2_340_000, '2.3 MB'],
  [5_000_000_000_000, '5,000 GB'],
])('writes the size %d as %s', (bytes, text) => {
  expect(sizeText(bytes)).toBe(text);
});
