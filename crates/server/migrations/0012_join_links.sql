-- The one-time link a person joins by, at most one for each. Only the token's SHA-256 is stored.
CREATE TABLE join_links (
    user_id INTEGER PRIMARY KEY REFERENCES users (id),
    token_hash TEXT NOT NULL UNIQUE,
    expires_at TEXT NOT NULL,
    created_by INTEGER NOT NULL REFERENCES users (id)
) STRICT;
