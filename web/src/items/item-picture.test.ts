import { afterEach, expect, test, vi } from 'vitest';
import type { Attachment, Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import { savedPictures, withFiles } from '../pictures/picture-order';
import { pictureFailure, savePictures, shownPicture } from './item-picture';

vi.mock('../files/upload-files', () => ({ uploadFiles: vi.fn() }));
afterEach(() => {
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

test('uploads new files one by one, after the others', async () => {
  uploads(31);
  uploads(32);
  const onUpdated = vi.fn();

  await expect(savePictures(item, added, onUpdated)).resolves.toEqual({ address: '/items/7' });

  expect(uploadFiles).toHaveBeenNthCalledWith(2, 'item', 7, [files[1]]);
  expect(onUpdated).toHaveBeenCalledWith({ ...item, image_ids: [12, 9, 31, 32] });
});

test('keeps what was uploaded when a file fails, and tells the page which', async () => {
  uploads(31);
  vi.mocked(uploadFiles).mockRejectedValueOnce(new Error('b.jpg: too large'));
  const onUpdated = vi.fn();
  const pictures = withFiles(added, [new File(['x'], 'c.jpg')]);

  const saved = await savePictures(item, pictures, onUpdated);

  expect(pictureFailure(saved.state)).toEqual({
    reason: 'b.jpg: too large. Not sent: c.jpg',
    shown: shownPicture(onUpdated.mock.calls[0]![0]),
  });
});

test('reads no failure from a page opened another way', () => {
  expect(pictureFailure(null)).toBeUndefined();
  expect(pictureFailure({ focusSearch: true })).toBeUndefined();
  expect(pictureFailure({ pictureFailure: { reason: 'too large' } })).toBeUndefined();
});
