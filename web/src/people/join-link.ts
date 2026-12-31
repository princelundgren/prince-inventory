/** The address of the join page for `token`, which stands after `#`, so that no server logs it. */
export function joinUrl(origin: string, token: string): string {
  return `${origin}/join#${token}`;
}

/** The token in the hash of the join page's address, or `null` if there is none. */
export function tokenFromHash(hash: string): string | null {
  return hash.slice(1) || null;
}
