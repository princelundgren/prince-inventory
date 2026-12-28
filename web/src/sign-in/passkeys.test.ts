import { afterEach, describe, expect, test, vi } from 'vitest';
import { ApiError } from '../api/request';
import {
  addProblem,
  makePasskey,
  passkeyObstacle,
  signInProblem,
  signWithPasskey,
  storeFailure,
} from './passkeys';

const api = {
  parseCreationOptionsFromJSON: () => undefined,
  parseRequestOptionsFromJSON: () => undefined,
  prototype: { toJSON: () => undefined },
};

const at = (hostname: string, isSecureContext = true, PublicKeyCredential: object = api) =>
  passkeyObstacle({ location: { hostname }, isSecureContext, PublicKeyCredential });

const refused = (status: number, code: string) =>
  new ApiError(status, code, 'the message of the server');

const dismissed = new DOMException('The operation was denied.', 'NotAllowedError');

describe('where passkeys can be', () => {
  test('at localhost and at a secure host name', () => {
    expect(at('localhost')).toBeUndefined();
    expect(at('inventory.example.com')).toBeUndefined();
  });

  test('not at an IP address, even a secure one', () => {
    expect(at('127.0.0.1')).toContain('IP address');
    expect(at('192.0.2.7', false)).toContain('IP address');
    expect(at('[::1]')).toContain('IP address');
  });

  test('not over plain http', () => {
    expect(at('inventory.example.com', false)).toBe('Passkeys need https, or localhost.');
  });

  test('not in a browser without any one of the functions that are used', () => {
    for (const missing of Object.keys(api)) {
      const partial = { ...api, [missing]: missing === 'prototype' ? {} : undefined };
      expect(at('localhost', true, partial), missing).toContain('This browser');
    }
    expect(
      passkeyObstacle({ location: { hostname: 'localhost' }, isSecureContext: true }),
    ).toContain('This browser');
  });
});

describe('asking the device', () => {
  afterEach(() => vi.unstubAllGlobals());

  test('hands it the parsed options and answers with the JSON of the credential', async () => {
    const credential = { toJSON: () => ({ id: 'abc' }) };
    const create = vi.fn(async () => credential);
    const get = vi.fn(async () => credential);
    vi.stubGlobal('PublicKeyCredential', {
      parseCreationOptionsFromJSON: (json: object) => ({ made: json }),
      parseRequestOptionsFromJSON: (json: object) => ({ asked: json }),
    });
    vi.stubGlobal('navigator', { credentials: { create, get } });

    await expect(makePasskey({ a: 1 })).resolves.toEqual({ id: 'abc' });
    await expect(signWithPasskey({ b: 2 })).resolves.toEqual({ id: 'abc' });

    expect(create).toHaveBeenCalledWith({ publicKey: { made: { a: 1 } } });
    expect(get).toHaveBeenCalledWith({ publicKey: { asked: { b: 2 } } });
  });

  test('treats a null credential as a dismissed request', async () => {
    vi.stubGlobal('PublicKeyCredential', {
      parseCreationOptionsFromJSON: (json: object) => json,
      parseRequestOptionsFromJSON: (json: object) => json,
    });
    vi.stubGlobal('navigator', {
      credentials: {
        create: vi.fn(async () => null),
        get: vi.fn(async () => null),
      },
    });

    await expect(makePasskey({})).rejects.toMatchObject({ name: 'NotAllowedError' });
    await expect(signWithPasskey({})).rejects.toMatchObject({ name: 'NotAllowedError' });
  });
});

describe('a sign-in that failed', () => {
  test('says nothing after the dialog was closed or aborted', () => {
    expect(signInProblem(null)).toBeNull();
    expect(signInProblem(dismissed)).toBeNull();
    expect(signInProblem(new DOMException('aborted', 'AbortError'))).toBeNull();
  });

  test('says that the passkey was refused, or what else went wrong', () => {
    expect(signInProblem(refused(401, 'passkey_refused'))).toBe('The passkey was refused.');
    expect(signInProblem(refused(409, 'passkeys_unavailable'))).toContain('No passkey works');
    expect(signInProblem(new DOMException('no user check', 'ConstraintError'))).toContain(
      'no user check',
    );
    expect(signInProblem(new TypeError('Failed to fetch'))).toBe('Failed to fetch');
  });
});

describe('adding that failed', () => {
  test('says the passkey may have been stored only if the server did not refuse it', () => {
    expect(addProblem(storeFailure(new TypeError('Failed to fetch')))).toContain('may have been');
    expect(addProblem(storeFailure(refused(401, 'passkey_refused')))).toBe(
      'Refused: the message of the server',
    );
    expect(addProblem(new TypeError('Failed to fetch'))).toBe(
      'No passkey was added: Failed to fetch',
    );
  });

  test('explains what the server and the device refuse', () => {
    expect(addProblem(new DOMException('excluded', 'InvalidStateError'))).toContain(
      'already has a passkey',
    );
    expect(addProblem(refused(409, 'passkeys_unavailable'))).toContain('public URL');
    expect(addProblem(refused(409, 'passkey_not_started'))).toContain('took too long');
  });
});
