import { expect, test } from 'vitest';
import { joinUrl, tokenFromHash } from './join-link';

test('puts the token of a join link after the hash, and reads it from there', () => {
  expect(joinUrl('https://a.example', 't')).toBe('https://a.example/join#t');
  expect(tokenFromHash('#t')).toBe('t');
  expect(tokenFromHash('')).toBeNull();
});
