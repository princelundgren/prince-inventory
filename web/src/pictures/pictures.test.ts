import { expect, test } from 'vitest';
import library from '../../../pictures/index.json';
import type { Picture } from '../api/generated/model';
import { DRAWING_URLS } from './drawings';
import { drawingUrl, findPictures, pictureCategories, suggestPicture } from './pictures';

function picture(id: string, name: string, category: string, words: string[] = []): Picture {
  return { id, name, category, words };
}

const drill = picture('cordless-drill', 'Cordless drill', 'Power tools', ['driver', 'battery']);
const hammer = picture('hammer', 'Hammer', 'Hand tools', ['claw', 'nail']);
const mallet = { ...picture('mallet', 'Mallet', 'Hand tools', ['rubber']), drawing: 'hammer' };
const saw = picture('saw', 'Saw', 'Hand tools', ['handsaw']);
const jigsaw = picture('jigsaw', 'Jigsaw', 'Power tools', ['saw']);
const all = [jigsaw, drill, hammer, mallet, saw];

const find = (itemName: string, query = '', category?: string) =>
  findPictures(all, { itemName, query, category });

test('puts names that match the item name first and keeps the rest in name order', () => {
  expect(find('Claw hammers')).toEqual({ suggested: [hammer], rest: [drill, jigsaw, mallet, saw] });
  expect(find('Bosch cordless drill 18V').suggested).toEqual([drill]);
  expect(find('').suggested).toEqual([]);
});

test('searches the start of every word, names before search words', () => {
  expect(find('', 'saw').rest).toEqual([saw, jigsaw]);
  expect(find('', 'cord dri').rest).toEqual([drill]);
  expect(find('Claw hammer', 'ru').rest).toEqual([mallet]);
  expect(find('', 'no such thing')).toEqual({ suggested: [], rest: [] });
});

test('keeps the names past the suggested ones in name order', () => {
  const saws = [...'ABCDEFGHIJKLM'].map((l) => picture(`saw-${l}`, `Saw ${l}`, 'Hand tools'));
  const found = findPictures([...saws, hammer], { itemName: 'saw', query: '', category: undefined });

  expect(found.suggested).toEqual(saws.slice(0, 12));
  expect(found.rest).toEqual([hammer, saws[12]]);
});

test('matches a name with a single letter in it', () => {
  const plain = picture('usb-cable', 'USB cable', 'Cables');
  const typeC = picture('usb-c-cable', 'USB-C cable', 'Cables');
  const found = findPictures([plain, typeC], {
    itemName: 'USB-C cable',
    query: '',
    category: undefined,
  });

  expect(found.suggested).toEqual([typeC, plain]);
});

test('keeps to the category', () => {
  expect(find('', 'saw', 'Hand tools').rest).toEqual([saw]);
  expect(pictureCategories(all)).toEqual(['Hand tools', 'Power tools']);
});

test('has a separate file for the drawing of every name, never a data: URL', () => {
  const urls = (library as Picture[]).map(drawingUrl);

  expect(urls).not.toContain(undefined);
  expect([...DRAWING_URLS.values()].filter((url) => url.startsWith('data:'))).toEqual([]);
  expect(drawingUrl(mallet)).toBe(DRAWING_URLS.get('hammer'));
});

test('suggests the longest name that the item name holds, the last word included', () => {
  const plainDrill = picture('drill', 'Drill', 'Power tools');
  const suggest = (itemName: string) => suggestPicture([plainDrill, drill, hammer], itemName)?.id;

  expect(suggest('Bosch cordless drill')).toBe('cordless-drill');
  expect(suggest('Hand drill')).toBe('drill');
  expect(suggest('Old hammers')).toBe('hammer');
  expect(suggest('Drill charger')).toBeUndefined();
  expect(suggest('Wallpaper')).toBeUndefined();
  expect(suggest('')).toBeUndefined();
});
