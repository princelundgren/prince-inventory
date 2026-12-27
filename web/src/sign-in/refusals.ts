import { hasCode } from '../api/request';

/** Which part of signing in the page asks for. */
export type SignInStep = 'password' | 'code';

/** The step that follows a failed sign-in. */
export function stepAfter(error: Error, step: SignInStep): SignInStep {
  if (hasCode(error, 'code_required')) {
    return 'code';
  }
  // The password was changed since it was taken.
  return hasCode(error, 'wrong_password') ? 'password' : step;
}

/** Whether nothing in `code` counts: the server ignores spaces and hyphens. */
export function isBlankCode(code: string): boolean {
  return /^[\s-]*$/.test(code);
}

export function passwordProblem(error: Error | null): string | undefined {
  return hasCode(error, 'wrong_password') ? 'The password is wrong.' : undefined;
}

/**
 * What the code field says. While codes are locked, a recovery code lets a change through, but only
 * signing in with one, or with a passkey, unlocks, so the two say different things.
 */
export function codeProblem(
  error: Error | null,
  use: 'sign-in' | 'change',
  offersPasskey = false,
): string | undefined {
  if (hasCode(error, 'wrong_code')) {
    return 'The code is wrong or was used already.';
  }
  if (hasCode(error, 'codes_locked')) {
    if (use === 'change') {
      return 'Too many wrong codes. Enter a recovery code. To use app codes again, sign out and sign in with a passkey or a recovery code.';
    }
    return offersPasskey
      ? 'Too many wrong codes. Use a passkey or a recovery code, or reset the password on the server.'
      : 'Too many wrong codes. Enter a recovery code, or reset the password on the server.';
  }
  return use === 'change' && hasCode(error, 'code_required') ? 'Enter a code.' : undefined;
}

/** Whether a change asks for a code: while codes are on, or once the server has asked for one. */
export function needsCode(isOn: boolean | undefined, error: Error | null): boolean {
  return isOn === true || codeProblem(error, 'change') !== undefined;
}

/** The failure of a change that no field and no other page shows. */
export function otherFailure(error: Error | null): Error | null {
  const isShown =
    passwordProblem(error) !== undefined ||
    codeProblem(error, 'change') !== undefined ||
    hasCode(error, 'unauthenticated');
  return isShown ? null : error;
}
