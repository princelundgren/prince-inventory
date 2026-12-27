import { expect, test } from 'vitest';
import { splitLinks } from './split-links';

const links = (text: string) =>
  splitLinks(text)
    .filter((part) => part.isLink)
    .map((part) => part.text);

test('keeps all of the text, in order', () => {
  expect(splitLinks('See http://a.test/x, then\n<b>this</b>.')).toEqual([
    { text: 'See ', isLink: false },
    { text: 'http://a.test/x', isLink: true },
    { text: ', then\n<b>this</b>.', isLink: false },
  ]);
  expect(splitLinks('')).toEqual([]);
});

test('finds every link, also after an address that is not one', () => {
  expect(splitLinks('https://. then https://a.test/1, https://b.test/2!')).toEqual([
    { text: 'https://. then ', isLink: false },
    { text: 'https://a.test/1', isLink: true },
    { text: ', ', isLink: false },
    { text: 'https://b.test/2', isLink: true },
    { text: '!', isLink: false },
  ]);
});

test.each([
  ['https://a.test/x.', 'https://a.test/x'],
  ['https://a.test/x?!', 'https://a.test/x'],
  ['(https://a.test/x).', 'https://a.test/x'],
  ['[see https://a.test/x]', 'https://a.test/x'],
  ['"https://a.test/x"', 'https://a.test/x'],
  ["'https://a.test/x';", 'https://a.test/x'],
  ['<https://a.test/x>', 'https://a.test/x'],
  ['`https://a.test/x`', 'https://a.test/x'],
  ['https://a.test/x_(v2)', 'https://a.test/x_(v2)'],
  ['(https://a.test/x_(v2))', 'https://a.test/x_(v2)'],
  ['HTTP://A.test/?a=1&b=[2]#c.d', 'HTTP://A.test/?a=1&b=[2]#c.d'],
  ['https://a.test/x\u202Egpj.exe', 'https://a.test/x'],
])('finds the link in %j', (text, link) => {
  expect(links(text)).toEqual([link]);
});

test.each([
  'www.a.test',
  'javascript:alert(1)',
  'data:text/html,x',
  'ftp://a.test/x',
  'xhttps://a.test',
  'https://',
  'https://.',
  'http://[',
])('leaves %j as text', (text) => {
  expect(links(text)).toEqual([]);
  expect(splitLinks(text).map((part) => part.text).join('')).toBe(text);
});

test.each(['.', ')'])('drops a description full of "%s" after a link', (trailing) => {
  const link = 'https://a.test/x';
  // The most characters a description can have.
  expect(links(link + trailing.repeat(16384 - link.length))).toEqual([link]);
});
