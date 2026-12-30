import { expect, test } from 'vitest';
import { patchToSend, picturePreview, type PictureChoice } from './picture-choice';

const file = new File(['x'], 'drill.jpg', { type: 'image/jpeg' });
const noChoice: PictureChoice = {
  upload: null,
  picture: '',
  openedPicture: '',
  shownUploadId: null,
  oldestUploadId: undefined,
};

test('sends the built-in choice only when no upload replaces it', () => {
  const patch = { name: 'Drill', picture: 'drill' };

  expect(patchToSend(patch, null)).toEqual(patch);
  expect(patchToSend(patch, file)).toEqual({ name: 'Drill' });
  expect(patchToSend({ picture: null }, file)).toEqual({});
});

test.each<[string, Partial<PictureChoice>, ReturnType<typeof picturePreview>]>([
  [
    'a new upload over everything',
    { upload: file, picture: 'drill', shownUploadId: 4 },
    { kind: 'new-upload', file },
  ],
  [
    'the built-in picture over an upload',
    { picture: 'drill', shownUploadId: 4 },
    { kind: 'built-in', id: 'drill' },
  ],
  ['the upload the item shows', { shownUploadId: 4 }, { kind: 'uploaded', attachmentId: 4 }],
  [
    'the oldest upload once the built-in picture is removed',
    { openedPicture: 'drill', oldestUploadId: 2 },
    { kind: 'uploaded', attachmentId: 2 },
  ],
  [
    'nothing yet while the uploads are read',
    { openedPicture: 'drill' },
    { kind: 'pending' },
  ],
  [
    'the suggestion for an item without uploads',
    { openedPicture: 'drill', oldestUploadId: null },
    { kind: 'suggested' },
  ],
  ['the suggestion for a new item', {}, { kind: 'suggested' }],
])('previews %s', (_case, choice, preview) => {
  expect(picturePreview({ ...noChoice, ...choice })).toEqual(preview);
});
