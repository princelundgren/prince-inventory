import { expect, test } from 'vitest';
import { readRefusal } from './refusal';
import { ApiError } from './request';

const refused = (detail: string, code = 'validation') =>
  readRefusal(new ApiError(422, code, detail));

test('finds the custom field that the server names by its key', () => {
  expect(
    refused("field 'product_url' must be an absolute http or https URL of at most 4096 characters"),
  ).toEqual({
    field: 'extra.product_url',
    problem: 'must be an absolute http or https URL of at most 4096 characters',
  });
});

test.each([
  ['name', 'name cannot be empty', 'cannot be empty'],
  ['tags', 'tag name cannot be empty', 'cannot be empty'],
  [
    'description',
    'description exceeds maximum length of 16384 characters (got 20000)',
    'exceeds maximum length of 16384 characters (got 20000)',
  ],
  [
    'quantity',
    'Failed to deserialize the JSON body into the target type: quantity: quantity cannot be negative (got -1) at line 1 column 29',
    'cannot be negative (got -1)',
  ],
  [
    'default',
    'default value must be an absolute http or https URL of at most 4096 characters',
    'must be an absolute http or https URL of at most 4096 characters',
  ],
  [
    'unit',
    'unit must not be blank or longer than 256 characters',
    'must not be blank or longer than 256 characters',
  ],
  [
    'choices',
    'a choice field needs 1 to 100 choices (got 0)',
    'a choice field needs 1 to 100 choices (got 0)',
  ],
  [
    'choices',
    'a choice must not be blank or longer than 256 characters',
    'a choice must not be blank or longer than 256 characters',
  ],
  ['choices', 'choices must be distinct', 'must be distinct'],
])('finds the %s that the server refused', (field, detail, problem) => {
  expect(refused(detail)).toEqual({ field, problem });
});

test('finds the key of a field, which the server reads from the address', () => {
  expect(
    refused(
      'Invalid URL: field key exceeds maximum length of 64 characters (got 70)',
      'invalid_request',
    ),
  ).toEqual({ field: 'key', problem: 'field key exceeds maximum length of 64 characters (got 70)' });
});

test('names no field for an answer that does not name one', () => {
  expect(refused('extra exceeds maximum size of 65536 bytes (got 70000)')).toBeUndefined();
  expect(refused('name cannot be empty', 'conflict')).toBeUndefined();
  expect(refused('Invalid URL: Cannot parse `x` to a `i64`', 'invalid_request')).toBeUndefined();
  expect(readRefusal(new Error('name cannot be empty'))).toBeUndefined();
});
