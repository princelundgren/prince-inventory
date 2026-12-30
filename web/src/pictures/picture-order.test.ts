import { expect, test } from 'vitest';
import { picturesChanged, savedPictures, withFiles } from './picture-order';

const file = (name: string) => new File(['x'], name, { type: 'image/jpeg' });
const keys = (pictures: { key: string | number }[]) => pictures.map(({ key }) => key);

test('adds files after the others, each with a key of its own', () => {
  const pictures = withFiles(savedPictures([4]), [file('a.jpg'), file('b.jpg')]);

  expect(keys(pictures)).toEqual([4, 'new-1', 'new-2']);
  expect(keys(withFiles(pictures.slice(2), [file('c.jpg')]))).toEqual(['new-2', 'new-3']);
});

test('has something to save once a file is added', () => {
  expect(picturesChanged(savedPictures([1, 2]), [1, 2])).toBe(false);
  expect(picturesChanged(withFiles(savedPictures([1]), [file('a.jpg')]), [1])).toBe(true);
});
