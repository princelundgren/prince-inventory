-- The one admin becomes the first person, and every credential gets an owner.
-- This runs in a transaction with foreign keys on, where `PRAGMA foreign_keys` does nothing. No
-- table references the rebuilt ones, so each is copied, dropped and replaced.
CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    -- The lowercased name, as for tags.
    name_key TEXT NOT NULL UNIQUE,
    password_hash TEXT,
    -- The user ID that the person's passkeys are made for, set when adding one is first started.
    passkey_user_id BLOB,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    removed_at TEXT
) STRICT;

INSERT INTO users (id, name, name_key, password_hash, passkey_user_id)
SELECT 1, 'admin', 'admin', password_hash, passkey_user_id FROM admin;

-- A key without an owner was made while there was no person.
ALTER TABLE api_keys ADD COLUMN user_id INTEGER REFERENCES users (id);
UPDATE api_keys SET user_id = (SELECT id FROM users);

CREATE TABLE sessions_new (
    token_hash TEXT PRIMARY KEY,
    expires_at TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users (id)
) STRICT, WITHOUT ROWID;
INSERT INTO sessions_new (token_hash, expires_at, user_id)
SELECT token_hash, expires_at, users.id FROM sessions, users;
DROP TABLE sessions;
ALTER TABLE sessions_new RENAME TO sessions;

-- One row for each person whose codes are on.
CREATE TABLE codes_new (
    user_id INTEGER PRIMARY KEY REFERENCES users (id),
    secret BLOB NOT NULL,
    -- The step of the last code used; only a later one is taken.
    last_step INTEGER NOT NULL,
    wrong_in_a_row INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO codes_new (user_id, secret, last_step, wrong_in_a_row)
SELECT users.id, secret, last_step, wrong_in_a_row FROM codes, users;
DROP TABLE codes;
ALTER TABLE codes_new RENAME TO codes;

CREATE TABLE recovery_codes_new (
    code_hash TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id)
) STRICT, WITHOUT ROWID;
INSERT INTO recovery_codes_new (code_hash, user_id)
SELECT code_hash, users.id FROM recovery_codes, users;
DROP TABLE recovery_codes;
ALTER TABLE recovery_codes_new RENAME TO recovery_codes;

CREATE TABLE passkeys_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users (id),
    name TEXT NOT NULL,
    -- The host name it was made at.
    host TEXT NOT NULL,
    credential_id BLOB NOT NULL UNIQUE,
    -- What `webauthn-rs` checks a sign-in against, as JSON.
    credential TEXT NOT NULL,
    -- The counter of the last sign-in; a later one must be higher, unless the device has none.
    counter INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_used_at TEXT,
    UNIQUE (user_id, name)
) STRICT;
INSERT INTO passkeys_new
    (id, user_id, name, host, credential_id, credential, counter, created_at, last_used_at)
SELECT p.id, users.id, p.name, p.host, p.credential_id, p.credential, p.counter, p.created_at,
    p.last_used_at
FROM passkeys AS p, users;
-- Removed passkeys' IDs stay used: the new table takes over the old one's highest.
DELETE FROM sqlite_sequence WHERE name = 'passkeys_new';
INSERT INTO sqlite_sequence (name, seq)
SELECT 'passkeys_new', seq FROM sqlite_sequence WHERE name = 'passkeys';
DROP TABLE passkeys;
ALTER TABLE passkeys_new RENAME TO passkeys;

DROP TABLE admin;
