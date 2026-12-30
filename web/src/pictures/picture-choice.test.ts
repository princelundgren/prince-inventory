import { expect, test } from 'vitest';
import { patchToSend, picturePreview, type PictureChoice } from './picture-choice';

const file = new File(['x'], 'drill.jpg', { type: 'image/jpeg' });
const noChoice: PictureChoice = {
  upload: null,
  picture: '',
  shownUploadId: null,
};

test('sends the built-in choice only when nothing is uploaded', () => {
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
    'the photo the item shows over a built-in picture',
    { picture: 'drill', shownUploadId: 4 },
    { kind: 'uploaded', attachmentId: 4 },
  ],
  ['the built-in picture of an item without photos', { picture: 'drill' }, { kind: 'built-in', id: 'drill' }],
  ['the suggestion for an item with neither', {}, { kind: 'suggested' }],
])('previews %s', (_case, choice, preview) => {
  expect(picturePreview({ ...noChoice, ...choice })).toEqual(preview);
});
