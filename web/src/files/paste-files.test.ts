import { expect, test, vi } from 'vitest';
import {
  handleFilePaste,
  isEditableTarget,
  pastedFiles,
  type ClipboardDataLike,
  type ClipboardItemLike,
} from './paste-files';

const FIXED_TIME = new Date('2026-12-28T23:45:01.000Z');

function fileItem(file: File | null): ClipboardItemLike {
  return { kind: 'file', getAsFile: () => file };
}

function stringItem(): ClipboardItemLike {
  return { kind: 'string', getAsFile: () => null };
}

test('returns no files for missing or text-only clipboard data', () => {
  expect(pastedFiles(null, FIXED_TIME)).toEqual([]);
  expect(pastedFiles(undefined, FIXED_TIME)).toEqual([]);
  expect(pastedFiles({ items: [stringItem()], files: [] }, FIXED_TIME)).toEqual([]);
});

test('prefers clipboardData.items without duplicating clipboardData.files', () => {
  const manual = new File(['pdf'], 'manual.pdf', { type: 'application/pdf' });
  const data: ClipboardDataLike = {
    items: [stringItem(), fileItem(manual), fileItem(null)],
    files: [manual],
  };

  const result = pastedFiles(data, FIXED_TIME);

  expect(result).toHaveLength(1);
  expect(result[0]).toBe(manual);
});

test('falls back to clipboardData.files when items yield no files', () => {
  const photo = new File(['jpg'], 'board-photo.jpg', { type: 'image/jpeg' });

  const result = pastedFiles({ items: [stringItem()], files: [photo] }, FIXED_TIME);

  expect(result).toHaveLength(1);
  expect(result[0]).toBe(photo);
});

test('keeps ordinary filenames untouched', () => {
  const files = [
    new File(['a'], 'receipt-2026.pdf', { type: 'application/pdf' }),
    new File(['b'], 'my-image.png', { type: 'image/png' }),
    new File(['c'], 'image-1.png', { type: 'image/png' }),
    new File(['d'], 'README', { type: 'text/plain' }),
  ];

  const result = pastedFiles({ files }, FIXED_TIME);

  expect(result).toEqual(files);
});

test.each([
  ['', 'image/png', 'pasted-image-2026-12-28-234501.png'],
  ['   ', 'image/jpeg', 'pasted-image-2026-12-28-234501.jpg'],
  ['image.png', 'image/png; charset=binary', 'pasted-image-2026-12-28-234501.png'],
  ['IMAGE.PNG', 'image/webp', 'pasted-image-2026-12-28-234501.webp'],
  ['image', 'image/gif', 'pasted-image-2026-12-28-234501.gif'],
  ['image.png', '', 'pasted-image-2026-12-28-234501.png'],
  ['blob', 'image/avif', 'pasted-image-2026-12-28-234501.avif'],
  ['blob', 'application/pdf', 'pasted-file-2026-12-28-234501.pdf'],
  ['.', 'text/plain', 'pasted-file-2026-12-28-234501.txt'],
  ['..', '', 'pasted-file-2026-12-28-234501'],
  ['', 'image/jxl', 'pasted-image-2026-12-28-234501.jxl'],
])('renames generic clipboard file %j (%j) to %j', async (name, type, expected) => {
  const original = new File(['hello'], name, { type, lastModified: 1_700_000_000_000 });

  const [normalized] = pastedFiles({ items: [fileItem(original)] }, FIXED_TIME);

  expect(normalized.name).toBe(expected);
  expect(normalized.type).toBe(original.type);
  expect(normalized.lastModified).toBe(original.lastModified);
  expect(await normalized.text()).toBe('hello');
});

test('avoids name collisions when multiple generic files arrive in one paste', () => {
  const existing = new File(['0'], 'pasted-image-2026-12-28-234501.png', { type: 'image/png' });
  const first = new File(['1'], 'image.png', { type: 'image/png' });
  const second = new File(['2'], '', { type: 'image/png' });

  const result = pastedFiles({ files: [existing, first, second] }, FIXED_TIME);

  expect(result.map((file) => file.name)).toEqual([
    'pasted-image-2026-12-28-234501.png',
    'pasted-image-2026-12-28-234501-2.png',
    'pasted-image-2026-12-28-234501-3.png',
  ]);
});

test.each([
  [{ tagName: 'INPUT', type: 'text' }, true],
  [{ tagName: 'INPUT' }, true],
  [{ tagName: 'TEXTAREA' }, true],
  [{ tagName: 'SELECT' }, true],
  [{ tagName: 'DIV', isContentEditable: true }, true],
  [{ parentElement: { isContentEditable: true } }, true],
  [{ tagName: 'INPUT', type: 'file' }, false],
  [{ tagName: 'BUTTON' }, false],
  [{ tagName: 'BODY', isContentEditable: false }, false],
  [null, false],
])('classifies editable target %j as %s', (target, expected) => {
  expect(isEditableTarget(target as EventTarget | null)).toBe(expected);
});

test('uploads normalized files and prevents default on a file paste', () => {
  const onFiles = vi.fn();
  const preventDefault = vi.fn();
  const screenshot = new File(['png'], 'image.png', { type: 'image/png' });

  handleFilePaste(
    {
      target: { tagName: 'BODY' } as unknown as EventTarget,
      clipboardData: { items: [fileItem(screenshot)] },
      preventDefault,
    },
    false,
    onFiles,
    FIXED_TIME,
  );

  expect(preventDefault).toHaveBeenCalledOnce();
  expect(onFiles).toHaveBeenCalledOnce();
  expect(onFiles.mock.calls[0][0].map((file: File) => file.name)).toEqual([
    'pasted-image-2026-12-28-234501.png',
  ]);
});

test('ignores text-only paste without calling preventDefault', () => {
  const onFiles = vi.fn();
  const preventDefault = vi.fn();

  handleFilePaste(
    {
      target: { tagName: 'BODY' } as unknown as EventTarget,
      clipboardData: { items: [stringItem()], files: [] },
      preventDefault,
    },
    false,
    onFiles,
    FIXED_TIME,
  );

  expect(preventDefault).not.toHaveBeenCalled();
  expect(onFiles).not.toHaveBeenCalled();
});

test('skips paste inside an editable input even when clipboard contains files', () => {
  const onFiles = vi.fn();
  const preventDefault = vi.fn();
  const screenshot = new File(['png'], 'image.png', { type: 'image/png' });

  handleFilePaste(
    {
      target: { tagName: 'INPUT', type: 'text' } as unknown as EventTarget,
      clipboardData: { items: [fileItem(screenshot)] },
      preventDefault,
    },
    false,
    onFiles,
    FIXED_TIME,
  );

  expect(preventDefault).not.toHaveBeenCalled();
  expect(onFiles).not.toHaveBeenCalled();
});

test('ignores paste events whose default was already prevented', () => {
  const onFiles = vi.fn();
  const preventDefault = vi.fn();
  const screenshot = new File(['png'], 'image.png', { type: 'image/png' });

  handleFilePaste(
    {
      target: { tagName: 'BODY' } as unknown as EventTarget,
      clipboardData: { items: [fileItem(screenshot)] },
      defaultPrevented: true,
      preventDefault,
    },
    false,
    onFiles,
    FIXED_TIME,
  );

  expect(preventDefault).not.toHaveBeenCalled();
  expect(onFiles).not.toHaveBeenCalled();
});

test('does not start a second upload while one is already pending', () => {
  const onFiles = vi.fn();
  const preventDefault = vi.fn();
  const screenshot = new File(['png'], 'image.png', { type: 'image/png' });

  handleFilePaste(
    {
      target: { tagName: 'BODY' } as unknown as EventTarget,
      clipboardData: { items: [fileItem(screenshot)] },
      preventDefault,
    },
    true,
    onFiles,
    FIXED_TIME,
  );

  expect(preventDefault).toHaveBeenCalledOnce();
  expect(onFiles).not.toHaveBeenCalled();
});
