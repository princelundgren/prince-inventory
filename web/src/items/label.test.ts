import { encode } from 'uqr';
import { expect, test } from 'vitest';
import { isThisComputerOnly, labelOrigin, labelsAddress, labelUrl, qrPath } from './label';

test('the labels of a list keep its filter, but not its page', () => {
  expect(labelsAddress({ q: 'drill', tag: [1, 2], offset: 50 })).toBe(
    '/labels?q=drill&tag=1&tag=2',
  );
  expect(labelsAddress({ offset: 50 })).toBe('/labels');
});

test('a label holds the address of its item', () => {
  expect(labelUrl('https://inventory.example', 7)).toBe('https://inventory.example/items/7');
  expect(labelUrl('https://example.github.io', 7, '/prince-inventory/', false)).toBe(
    'https://example.github.io/prince-inventory/items/7',
  );
  expect(labelUrl('https://example.github.io', 7, '/prince-inventory/', true)).toBe(
    'https://example.github.io/prince-inventory/#/items/7',
  );
  expect(labelUrl('http://localhost:5173', 7, '/', true)).toBe('http://localhost:5173/#/items/7');
});

test('labelOrigin includes a subpath base when present', () => {
  expect(labelOrigin('https://inventory.example', '/')).toBe('https://inventory.example');
  expect(labelOrigin('https://example.github.io', '/prince-inventory/')).toBe(
    'https://example.github.io/prince-inventory/',
  );
  expect(labelOrigin('https://example.github.io', '/prince-inventory')).toBe(
    'https://example.github.io/prince-inventory/',
  );
});

test.each([
  'localhost',
  'app.localhost',
  '127.0.0.1',
  '127.255.0.9',
  '0.0.0.0',
  '[::1]',
  '[::]',
])('%s can be opened by this computer only', (hostname) => {
  expect(isThisComputerOnly(hostname)).toBe(true);
});

test.each(['192.0.2.1', 'inventory.local', 'mylocalhost', '127.example.com', '[2001:db8::1]'])(
  '%s can be opened by others too',
  (hostname) => {
    expect(isThisComputerOnly(hostname)).toBe(false);
  },
);

test('the path draws the dark modules of the code and no others', () => {
  const text = labelUrl('https://inventory.example', 7);
  const { size, data } = encode(text, { ecc: 'M', border: 4 });
  const dark = data.flatMap((row, y) => row.flatMap((isDark, x) => (isDark ? [`${x} ${y}`] : [])));

  const qr = qrPath(text);

  const squares = [...qr.path.matchAll(/M(\d+ \d+)h1v1h-1z/g)];
  expect(squares.map(([, at]) => at)).toEqual(dark);
  expect(squares.map(([square]) => square).join('')).toBe(qr.path);
  expect(qr.size).toBe(size);
});
