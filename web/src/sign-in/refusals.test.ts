import { describe, expect, test } from 'vitest';
import { ApiError } from '../api/request';
import {
  codeProblem,
  isBlankCode,
  needsCode,
  otherFailure,
  passwordProblem,
  stepAfter,
} from './refusals';

const refused = (code: string) => new ApiError(401, code, 'the message of the server');

describe('the step of signing in', () => {
  test('asks for the code once the password is right', () => {
    expect(stepAfter(refused('code_required'), 'password')).toBe('code');
  });

  test('stays at the code after a wrong one, or when codes are locked', () => {
    expect(stepAfter(refused('wrong_code'), 'code')).toBe('code');
    expect(stepAfter(refused('codes_locked'), 'code')).toBe('code');
  });

  test('goes back to the password when that is wrong by now', () => {
    expect(stepAfter(refused('wrong_password'), 'code')).toBe('password');
  });

  test('stays where it was when the server gave no answer', () => {
    expect(stepAfter(new TypeError('Failed to fetch'), 'code')).toBe('code');
  });
});

test('spaces and hyphens alone are no code to send', () => {
  expect(['', ' ', '-', ' - - '].map(isBlankCode)).toEqual([true, true, true, true]);
  expect(['123 456', 'abcd-efgh'].map(isBlankCode)).toEqual([false, false]);
});

test('a locked code asks for a recovery code, and only signing in offers the reset', () => {
  expect(codeProblem(refused('codes_locked'), 'sign-in')).toContain('reset the password');
  expect(codeProblem(refused('codes_locked'), 'change')).not.toContain('reset the password');
  expect(codeProblem(refused('codes_locked'), 'change')).toContain('sign out');
});

test('a locked code points to a passkey where the sign-in page offers one', () => {
  expect(codeProblem(refused('codes_locked'), 'sign-in', true)).toContain('Use a passkey');
  expect(codeProblem(refused('codes_locked'), 'sign-in')).not.toContain('passkey');
});

test('asking for the code at sign-in is not a problem with it', () => {
  expect(codeProblem(refused('code_required'), 'sign-in')).toBeUndefined();
});

test('a change asks for a code while codes are on, or when the server says so', () => {
  expect(needsCode(true, null)).toBe(true);
  expect(needsCode(false, null)).toBe(false);
  expect(needsCode(undefined, null)).toBe(false);
  expect(needsCode(false, refused('code_required'))).toBe(true);
  expect(needsCode(undefined, refused('wrong_code'))).toBe(true);
});

test('what a field shows, or the sign-in page, is not shown again', () => {
  for (const code of ['wrong_password', 'wrong_code', 'codes_locked', 'code_required']) {
    expect(otherFailure(refused(code))).toBeNull();
  }
  expect(otherFailure(refused('unauthenticated'))).toBeNull();
  const busy = new ApiError(503, 'busy', 'too many attempts are waiting');
  expect(otherFailure(busy)).toBe(busy);
  expect(passwordProblem(busy)).toBeUndefined();
});
