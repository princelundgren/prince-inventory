import { afterEach, expect, test, vi } from 'vitest';
import { patchItem } from '../api/generated/client';
import type { Attachment, Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import { addPicture, pictureFailure, shownPicture } from './item-picture';

vi.mock('../api/generated/client', () => ({ patchItem: vi.fn() }));
vi.mock('../files/upload-files', () => ({ uploadFiles: vi.fn() }));
afterEach(() => {
  vi.mocked(patchItem).mockReset();
  vi.mocked(uploadFiles).mockReset();
});

const item = { id: 7, name: 'Drill', picture: 'drill', primary_image_id: null } as Item;
const file = new File(['x'], 'drill.jpg', { type: 'image/jpeg' });
const uploaded = [{ id: 31 } as Attachment];

test('uploads the file, makes it the picture and opens the item’s page', async () => {
  vi.mocked(uploadFiles).mockResolvedValue(uploaded);

  const updated = { ...item, primary_image_id: 31 };
  vi.mocked(patchItem).mockResolvedValue(updated);
  const onUpdated = vi.fn();

  await expect(addPicture(item, file, onUpdated)).resolves.toEqual({ address: '/items/7' });

  expect(onUpdated).toHaveBeenCalledWith(updated);

  expect(uploadFiles).toHaveBeenCalledWith('item', 7, [file]);
  expect(patchItem).toHaveBeenCalledWith(7, { picture_attachment_id: 31 });
});

test.each([
  ['the upload', () => vi.mocked(uploadFiles).mockRejectedValue(new Error('too large'))],
  [
    'setting the picture',
    () => {
      vi.mocked(uploadFiles).mockResolvedValue(uploaded);
      vi.mocked(patchItem).mockRejectedValue(new Error('too large'));
    },
  ],
])('keeps the item when %s fails, and tells its page why', async (_step, fail) => {
  fail();

  const onUpdated = vi.fn();

  const saved = await addPicture(item, file, onUpdated);

  expect(onUpdated).not.toHaveBeenCalled();

  expect(saved.address).toBe('/items/7');
  expect(pictureFailure(saved.state)).toEqual({ reason: 'too large', shown: shownPicture(item) });
  expect(saved.problem).toBe('Drill was saved, but its picture was not set: too large');
});

test('reads no failure from a page opened another way', () => {
  expect(pictureFailure(null)).toBeUndefined();
  expect(pictureFailure({ focusSearch: true })).toBeUndefined();
  expect(pictureFailure({ pictureFailure: { reason: 'too large' } })).toBeUndefined();
});
