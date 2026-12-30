import { afterEach, expect, test, vi } from 'vitest';
import { patchItem } from '../api/generated/client';
import type { Attachment, Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import { movedPicture, savedPictures, withFiles } from '../pictures/picture-order';
import { pictureFailure, savePictures, shownPicture, uploadPictures } from './item-picture';

vi.mock('../api/generated/client', () => ({ patchItem: vi.fn() }));
vi.mock('../files/upload-files', () => ({ uploadFiles: vi.fn() }));
afterEach(() => {
  vi.mocked(patchItem).mockReset();
  vi.mocked(uploadFiles).mockReset();
});

const item = {
  id: 7,
  name: 'Drill',
  picture: 'drill',
  image_ids: [12, 9],
  primary_image_id: 12,
} as Item;
const files = ['a.jpg', 'b.jpg'].map((name) => new File(['x'], name, { type: 'image/jpeg' }));
const added = withFiles(savedPictures(item.image_ids), files);
const uploads = (id: number) => vi.mocked(uploadFiles).mockResolvedValueOnce([{ id } as Attachment]);

test('uploads new files one by one, and sends no order that the server has', async () => {
  uploads(31);
  uploads(32);
  const onUpdated = vi.fn();

  await expect(savePictures(item, added, onUpdated)).resolves.toEqual({ address: '/items/7' });

  expect(uploadFiles).toHaveBeenNthCalledWith(2, 'item', 7, [files[1]]);
  expect(patchItem).not.toHaveBeenCalled();
  expect(onUpdated).toHaveBeenCalledWith({ ...item, image_ids: [12, 9, 31, 32] });
});

test('sends the order that was chosen after the uploads', async () => {
  uploads(31);
  uploads(32);
  vi.mocked(patchItem).mockResolvedValue(item);

  await savePictures(item, movedPicture(added, 'new-2', 0), vi.fn());

  expect(uploadFiles).toHaveBeenNthCalledWith(1, 'item', 7, [files[1]]);
  expect(patchItem).toHaveBeenCalledWith(7, { picture_attachment_ids: [31, 12, 9, 32] });
});

test('keeps what was uploaded when a file fails, and tells the page which', async () => {
  uploads(31);
  vi.mocked(uploadFiles).mockRejectedValueOnce(new Error('b.jpg: too large'));
  vi.mocked(patchItem).mockResolvedValue({ ...item, image_ids: [31, 12, 9] });
  const onUpdated = vi.fn();
  const pictures = movedPicture(
    withFiles(added, [new File(['x'], 'c.jpg')]),
    'new-1',
    0,
  );

  const saved = await savePictures(item, pictures, onUpdated);

  expect(patchItem).toHaveBeenCalledWith(7, { picture_attachment_ids: [31, 12, 9] });
  expect(pictureFailure(saved.state)).toEqual({
    reason: 'b.jpg: too large. Not sent: c.jpg',
    shown: shownPicture(onUpdated.mock.calls[0]![0]),
    isFirst: false,
  });
});

test('asks for the first place again when the file meant for it fails', async () => {
  vi.mocked(uploadFiles).mockRejectedValueOnce(new Error('a.jpg: too large'));

  const saved = await savePictures(item, movedPicture(added, 'new-1', 0), vi.fn());

  expect(pictureFailure(saved.state)?.isFirst).toBe(true);
});

test('keeps the order that was not saved, to send again', async () => {
  vi.mocked(patchItem).mockRejectedValue(new Error('offline'));

  const saved = await savePictures(item, savedPictures([9, 12]), vi.fn());

  expect(pictureFailure(saved.state)?.order).toEqual([9, 12]);
  expect(saved.problem).toBe('Drill was saved, but the order of its pictures was not: offline');
});

test('tells of an order that was not saved, after a file that failed', async () => {
  uploads(31);
  vi.mocked(uploadFiles).mockRejectedValueOnce(new Error('b.jpg: too large'));
  vi.mocked(patchItem).mockRejectedValue(new Error('offline'));

  const saved = await savePictures(item, movedPicture(added, 'new-1', 0), vi.fn());

  expect(pictureFailure(saved.state)?.reason).toBe(
    'b.jpg: too large. The order of its pictures was not saved: offline',
  );
});

test('puts pictures uploaded again first only if asked to', async () => {
  uploads(31);
  await uploadPictures(item, files.slice(0, 1), false);
  expect(patchItem).not.toHaveBeenCalled();

  uploads(32);
  await uploadPictures(item, files.slice(1), true);
  expect(patchItem).toHaveBeenCalledWith(7, { picture_attachment_ids: [32, 12, 9] });
});

test('reads no failure from a page opened another way', () => {
  expect(pictureFailure(null)).toBeUndefined();
  expect(pictureFailure({ focusSearch: true })).toBeUndefined();
  expect(pictureFailure({ pictureFailure: { reason: 'too large' } })).toBeUndefined();
});
