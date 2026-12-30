import { expect, test } from 'vitest';
import {
  movedPicture,
  orderToSend,
  picturesChanged,
  savedPictures,
  withFiles,
} from './picture-order';

const file = (name: string) => new File(['x'], name, { type: 'image/jpeg' });
const keys = (pictures: { key: string | number }[]) => pictures.map(({ key }) => key);

test('adds files after the others, each with a key of its own', () => {
  const pictures = withFiles(savedPictures([4]), [file('a.jpg'), file('b.jpg')]);

  expect(keys(pictures)).toEqual([4, 'new-1', 'new-2']);
  expect(keys(withFiles(pictures.slice(2), [file('c.jpg')]))).toEqual(['new-2', 'new-3']);
});

test('moves a picture to another place', () => {
  const pictures = savedPictures([1, 2, 3]);

  expect(keys(movedPicture(pictures, 3, 0))).toEqual([3, 1, 2]);
  expect(keys(movedPicture(pictures, 1, 2))).toEqual([2, 3, 1]);
  expect(keys(movedPicture(pictures, 9, 0))).toEqual([1, 2, 3]);
});

test('has something to save for a new file or another order only', () => {
  expect(picturesChanged(savedPictures([1, 2]), [1, 2])).toBe(false);
  expect(picturesChanged(savedPictures([2, 1]), [1, 2])).toBe(true);
  expect(picturesChanged(withFiles(savedPictures([1]), [file('a.jpg')]), [1])).toBe(true);
});

test('sends no order when new files stay after the others', () => {
  const pictures = withFiles(savedPictures([1, 2]), [file('a.jpg')]);

  expect(orderToSend(pictures, new Map([['new-1', 7]]), [1, 2, 7])).toBeUndefined();
});

test('sends the final order, without what was not uploaded or is gone', () => {
  const pictures = movedPicture(
    withFiles(savedPictures([1, 2]), [file('a.jpg'), file('b.jpg')]),
    'new-1',
    0,
  );

  expect(orderToSend(pictures, new Map([['new-1', 7]]), [2, 7])).toEqual([7, 2]);
});

test('names at most 1000 pictures', () => {
  const ids = Array.from({ length: 1000 }, (_, index) => index + 1);
  const pictures = movedPicture(withFiles(savedPictures(ids), [file('a.jpg')]), 'new-1', 0);

  const order = orderToSend(pictures, new Map([['new-1', 2000]]), [...ids, 2000]);

  expect(order).toHaveLength(1000);
  expect(order?.[0]).toBe(2000);
});
