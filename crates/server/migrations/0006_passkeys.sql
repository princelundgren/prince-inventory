-- The user ID that every passkey is made for, set when adding one is first started.
ALTER TABLE admin ADD COLUMN passkey_user_id BLOB;

CREATE TABLE passkeys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    -- The host name it was made at.
    host TEXT NOT NULL,
    credential_id BLOB NOT NULL UNIQUE,
    -- What `webauthn-rs` checks a sign-in against, as JSON.
    credential TEXT NOT NULL,
    -- The counter of the last sign-in; a later one must be higher, unless the device has none.
    counter INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_used_at TEXT
) STRICT;
