import { afterEach, expect, test, vi } from 'vitest';
import {
  contentAddress,
  registerAttachmentUrlResolver,
  thumbnailAddress,
  type ThumbnailSize,
} from './files-query';

afterEach(() => {
  vi.unstubAllEnvs();
  registerAttachmentUrlResolver(null);
});

test('builds server addresses for originals and sized thumbnails', () => {
  expect(contentAddress(42)).toBe('/api/v1/attachments/42/content');
  for (const size of ['sm', 'md', 'lg'] as const satisfies readonly ThumbnailSize[]) {
    expect(thumbnailAddress(42, size)).toBe(`/api/v1/attachments/42/thumbnail?size=${size}`);
  }
});

test('resolves in-memory attachment URLs in demo mode when a resolver is registered', () => {
  vi.stubEnv('VITE_DEMO', '1');
  registerAttachmentUrlResolver((id) => `blob:demo-${id}`);

  expect(contentAddress(7)).toBe('blob:demo-7');
  expect(thumbnailAddress(7, 'sm')).toBe('blob:demo-7');
  expect(thumbnailAddress(7, 'md')).toBe('blob:demo-7');
  expect(thumbnailAddress(7, 'lg')).toBe('blob:demo-7');
});

test('falls back to server paths in demo mode before a resolver is registered', () => {
  vi.stubEnv('VITE_DEMO', '1');

  expect(contentAddress(7)).toBe('/api/v1/attachments/7/content');
  expect(thumbnailAddress(7, 'sm')).toBe('/api/v1/attachments/7/thumbnail?size=sm');
});

test('ignores a registered demo resolver outside demo mode', () => {
  registerAttachmentUrlResolver((id) => `blob:demo-${id}`);

  expect(contentAddress(7)).toBe('/api/v1/attachments/7/content');
  expect(thumbnailAddress(7, 'lg')).toBe('/api/v1/attachments/7/thumbnail?size=lg');
});
