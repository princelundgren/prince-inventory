import { isRefused } from '../api/query-client';
import { hasCode } from '../api/request';
import { writeFailure } from '../api/use-write';

/** What of the browser decides whether it can have passkeys where the page is. */
export interface PasskeyBrowser {
  location: { hostname: string };
  isSecureContext: boolean;
  PublicKeyCredential?: object;
}

/** Why there are no passkeys in this browser at this address, or `undefined` if there may be. */
export function passkeyObstacle(browser: PasskeyBrowser): string | undefined {
  const { hostname } = browser.location;
  // An IPv6 address is in brackets, and the browser writes every IPv4 address as four numbers.
  if (hostname.startsWith('[') || /^\d+\.\d+\.\d+\.\d+$/.test(hostname)) {
    return 'Passkeys do not work at an IP address. Open the app by name, over https or at localhost.';
  }
  if (!browser.isSecureContext) {
    return 'Passkeys need https, or localhost.';
  }
  const api = browser.PublicKeyCredential as Partial<typeof PublicKeyCredential> | undefined;
  const hasFunctions =
    typeof api?.parseCreationOptionsFromJSON === 'function' &&
    typeof api.parseRequestOptionsFromJSON === 'function' &&
    typeof api.prototype?.toJSON === 'function';
  return hasFunctions
    ? undefined
    : 'This browser cannot use passkeys here. They need Safari 18.4, Chrome 129, Firefox 119 or newer.';
}

/** Asks the device for a new passkey. The answer is what the server takes. */
export async function makePasskey(options: object): Promise<Record<string, unknown>> {
  const publicKey = PublicKeyCredential.parseCreationOptionsFromJSON(
    options as PublicKeyCredentialCreationOptionsJSON,
  );
  return toJson(await navigator.credentials.create({ publicKey }));
}

/** Asks the device to sign with a passkey. The answer is what the server takes. */
export async function signWithPasskey(options: object): Promise<Record<string, unknown>> {
  const publicKey = PublicKeyCredential.parseRequestOptionsFromJSON(
    options as PublicKeyCredentialRequestOptionsJSON,
  );
  return toJson(await navigator.credentials.get({ publicKey }));
}

function toJson(credential: Credential | null): Record<string, unknown> {
  if (credential === null) {
    throw new DOMException('No passkey was returned.', 'NotAllowedError');
  }
  return { ...(credential as PublicKeyCredential).toJSON() };
}

/** Whether the browser's dialog was closed or timed out, which the browser does not tell apart. */
export function isDismissed(error: Error | null): boolean {
  return error?.name === 'NotAllowedError' || error?.name === 'AbortError';
}

/** Why signing in with a passkey failed, or `null` if there is nothing to tell. */
export function signInProblem(error: Error | null): string | null {
  if (error === null || isDismissed(error)) {
    return null;
  }
  if (hasCode(error, 'passkey_refused')) {
    return 'The passkey was refused.';
  }
  if (hasCode(error, 'passkeys_unavailable')) {
    return 'No passkey works at this address any more.';
  }
  return error instanceof DOMException ? browserProblem(error) : error.message;
}

/** A passkey that the device made and the server may or may not have stored. */
export class Unconfirmed extends Error {
  constructor(cause: Error) {
    super(cause.message, { cause });
  }
}

/** Passes on a failure to store a passkey, marked if the server did not refuse it. */
export function storeFailure(error: Error): Error {
  return isRefused(error) ? error : new Unconfirmed(error);
}

/** Why adding a passkey failed, for what no field says. A dismissed dialog is no failure. */
export function addProblem(error: Error): string {
  if (error instanceof Unconfirmed) {
    return writeFailure(error.cause as Error);
  }
  if (error.name === 'InvalidStateError') {
    return 'This device already has a passkey for this address.';
  }
  if (error instanceof DOMException) {
    return browserProblem(error);
  }
  if (hasCode(error, 'passkeys_unavailable')) {
    return 'Passkeys do not work at this address. They need localhost, or an https address that is a public URL of the server.';
  }
  if (hasCode(error, 'passkey_not_started')) {
    return 'That took too long. Add the passkey again.';
  }
  return isRefused(error) ? writeFailure(error) : `No passkey was added: ${error.message}`;
}

function browserProblem(error: DOMException): string {
  return `The browser could not use a passkey: ${error.message}`;
}
