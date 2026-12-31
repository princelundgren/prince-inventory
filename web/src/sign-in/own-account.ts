import type { QueryClient } from '@tanstack/react-query';
import { changePassword, renameMe } from '../api/generated/client';
import { readRefusal } from '../api/refusal';
import { hasCode } from '../api/request';
import { renewSession } from '../api/session';

/** Changes your own password. A blank `code` is left out, since codes may be off. */
export function changeOwnPassword(
  password: string,
  newPassword: string,
  code?: string | null,
): Promise<void> {
  const change = { password, new_password: newPassword };
  return changePassword(code ? { ...change, code } : change);
}

/**
 * Renames you, then drops all data and asks who is signed in, since comments carry the name. The
 * page is mounted anew.
 */
export async function renameMyself(queryClient: QueryClient, name: string): Promise<void> {
  await renameMe({ name });
  await renewSession(queryClient);
}

/** What the name field says after a refused rename. */
export function nameProblem(error: Error | null): string | undefined {
  if (hasCode(error, 'conflict')) {
    return 'Another person has this name, perhaps one who was removed.';
  }
  const refusal = error === null ? undefined : readRefusal(error);
  return refusal?.field === 'name' ? `The name ${refusal.problem}.` : undefined;
}

/** What the new password's field says after the server refused it. */
export function newPasswordProblem(error: Error | null): string | undefined {
  return hasCode(error, 'validation') && error!.message.startsWith('a password ')
    ? `${error!.message.replace(/^a/, 'A')}.`
    : undefined;
}

/** Whether to say the repeated password differs: not while it is still being typed. */
export function isMismatch(password: string, repeated: string, hasSubmitted: boolean): boolean {
  const isStillTyping = !hasSubmitted && password.startsWith(repeated);
  return repeated !== '' && repeated !== password && !isStillTyping;
}
