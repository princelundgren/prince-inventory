-- One row while codes are on.
CREATE TABLE codes (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    secret BLOB NOT NULL,
    -- The step of the last code used; only a later one is taken.
    last_step INTEGER NOT NULL,
    wrong_in_a_row INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE recovery_codes (
    code_hash TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;
