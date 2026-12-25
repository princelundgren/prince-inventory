import { expect, test } from 'vitest';
import { tagChanges, tagOption, tagSource } from './tag-options';

const cable = { id: 1, name: 'cable' };
const usb = { id: 2, name: 'USB' };

test('finds a tag by a part of its name, ignoring case', async () => {
  const source = tagSource([cable, usb]);

  expect(await source.search(' sB ')).toEqual([tagOption(usb)]);
  expect(await source.search('c')).toEqual([tagOption(cable)]);
});

test('puts the tag with exactly the typed name first', async () => {
  const names = ['a usb', 'b usb', 'USB', 'usb c'];
  const found = await tagSource(names.map((name, id) => ({ id, name }))).search('usb');

  expect(found.map(({ label }) => label)).toEqual(['USB', 'a usb', 'b usb', 'usb c']);
});

test('works out every tag that was added, removed and typed', () => {
  const chosen = [tagOption(usb), { id: 'new', label: 'new' }, { id: '1', label: '1' }];

  expect(tagChanges([cable], chosen)).toEqual({ created: ['new', '1'], added: [2], removed: [1] });
});

test('changes nothing when the tags are the same', () => {
  expect(tagChanges([cable, usb], [tagOption(usb), tagOption(cable)])).toEqual({
    created: [],
    added: [],
    removed: [],
  });
});
