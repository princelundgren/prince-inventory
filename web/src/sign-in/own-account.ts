import type { QueryClient } from '@tanstack/react-query';
import { renameMe } from '../api/generated/client';
import { readRefusal } from '../api/refusal';
import { hasCode } from '../api/request';
import { renewSession } from '../api/session';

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
