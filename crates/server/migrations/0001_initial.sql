CREATE TABLE locations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    parent_id INTEGER REFERENCES locations (id),
    description TEXT NOT NULL DEFAULT '',
    extra TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra) AND json_type(extra) = 'object'),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX locations_parent_id ON locations (parent_id);

CREATE TABLE items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    quantity INTEGER NOT NULL DEFAULT 1 CHECK (quantity >= 0),
    location_id INTEGER REFERENCES locations (id),
    extra TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(extra) AND json_type(extra) = 'object'),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX items_location_id ON items (location_id);

-- name_key is the lowercased name: SQLite's NOCASE folds ASCII only.
CREATE TABLE tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    name_key TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE item_tags (
    item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags (id) ON DELETE CASCADE,
    PRIMARY KEY (item_id, tag_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX item_tags_tag_id ON item_tags (tag_id);

CREATE TABLE attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type TEXT NOT NULL CHECK (entity_type IN ('item', 'location')),
    entity_id INTEGER NOT NULL,
    filename TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX attachments_entity ON attachments (entity_type, entity_id);
CREATE INDEX attachments_sha256 ON attachments (sha256);

CREATE TABLE extra_field_definitions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type TEXT NOT NULL CHECK (entity_type IN ('item', 'location')),
    key TEXT NOT NULL,
    name TEXT NOT NULL,
    field_type TEXT NOT NULL
        CHECK (field_type IN ('text', 'integer', 'float', 'boolean', 'date', 'url', 'choice')),
    unit TEXT,
    default_value TEXT,
    choices TEXT CHECK (json_valid(choices) AND json_type(choices) = 'array'),
    multi_choice INTEGER NOT NULL DEFAULT 0 CHECK (multi_choice IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    UNIQUE (entity_type, key)
) STRICT;

CREATE TABLE api_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    key_hash TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_used_at TEXT,
    revoked_at TEXT
) STRICT;

-- One searchable document per item: values of its custom fields, not their keys.
CREATE VIEW item_documents AS
SELECT
    i.id,
    i.name,
    i.description,
    (SELECT group_concat(t.name, ' ')
        FROM item_tags it JOIN tags t ON t.id = it.tag_id
        WHERE it.item_id = i.id) AS tags,
    (SELECT group_concat(f.value, ' ')
        FROM json_tree(i.extra) f
        WHERE f.type IN ('text', 'integer', 'real')) AS field_values
FROM items i;

CREATE VIRTUAL TABLE item_search USING fts5 (
    name, description, tags, field_values,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER items_search_insert AFTER INSERT ON items BEGIN
    INSERT INTO item_search (rowid, name, description, tags, field_values)
    SELECT * FROM item_documents WHERE id = new.id;
END;

CREATE TRIGGER items_search_update AFTER UPDATE OF name, description, extra ON items
WHEN new.name <> old.name OR new.description <> old.description OR new.extra <> old.extra
BEGIN
    DELETE FROM item_search WHERE rowid = old.id;
    INSERT INTO item_search (rowid, name, description, tags, field_values)
    SELECT * FROM item_documents WHERE id = new.id;
END;

CREATE TRIGGER items_search_delete AFTER DELETE ON items BEGIN
    DELETE FROM item_search WHERE rowid = old.id;
END;

CREATE TRIGGER item_tags_search_insert AFTER INSERT ON item_tags BEGIN
    DELETE FROM item_search WHERE rowid = new.item_id;
    INSERT INTO item_search (rowid, name, description, tags, field_values)
    SELECT * FROM item_documents WHERE id = new.item_id;
END;

-- Also fires when deleting a tag or an item cascades here.
CREATE TRIGGER item_tags_search_delete AFTER DELETE ON item_tags BEGIN
    DELETE FROM item_search WHERE rowid = old.item_id;
    INSERT INTO item_search (rowid, name, description, tags, field_values)
    SELECT * FROM item_documents WHERE id = old.item_id;
END;

CREATE TRIGGER tags_search_rename AFTER UPDATE OF name ON tags
WHEN new.name <> old.name
BEGIN
    DELETE FROM item_search
    WHERE rowid IN (SELECT item_id FROM item_tags WHERE tag_id = new.id);
    INSERT INTO item_search (rowid, name, description, tags, field_values)
    SELECT * FROM item_documents
    WHERE id IN (SELECT item_id FROM item_tags WHERE tag_id = new.id);
END;
