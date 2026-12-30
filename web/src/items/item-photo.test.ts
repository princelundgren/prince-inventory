import { afterEach, expect, test, vi } from 'vitest';
import type { Item } from '../api/generated/model';
import { uploadFiles } from '../files/upload-files';
import { addPhoto, photoFailure } from './item-photo';

vi.mock('../files/upload-files', () => ({ uploadFiles: vi.fn() }));
afterEach(() => vi.mocked(uploadFiles).mockReset());

const item = { id: 7, name: 'Drill' } as Item;
const photo = new File(['x'], 'drill.jpg', { type: 'image/jpeg' });

test('uploads the photo to the saved item and opens its page', async () => {
  await expect(addPhoto(item, photo)).resolves.toEqual({ address: '/items/7' });
  expect(uploadFiles).toHaveBeenCalledWith('item', 7, [photo]);
});

test('keeps the item when the upload fails, and tells its page why', async () => {
  vi.mocked(uploadFiles).mockRejectedValue(new Error('drill.jpg: too large'));

  const saved = await addPhoto(item, photo);

  expect(saved.address).toBe('/items/7');
  expect(photoFailure(saved.state)).toBe('drill.jpg: too large');
  expect(saved.problem).toBe('Drill was saved, but its photo was not added: drill.jpg: too large');
});

test('reads no failure from a page opened another way', () => {
  expect(photoFailure(null)).toBeUndefined();
  expect(photoFailure({ focusSearch: true })).toBeUndefined();
});
