CREATE TABLE comments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type TEXT NOT NULL CHECK (entity_type IN ('item', 'location')),
    entity_id INTEGER NOT NULL,
    body TEXT NOT NULL CHECK (trim(body) <> ''),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX comments_entity ON comments (entity_type, entity_id, id);

DROP TRIGGER items_search_insert;
DROP TRIGGER items_search_update;
DROP TRIGGER items_search_delete;
DROP TRIGGER item_tags_search_insert;
DROP TRIGGER item_tags_search_delete;
DROP TRIGGER tags_search_rename;
DROP TABLE item_search;
DROP VIEW item_documents;

-- One searchable document per item: values of its custom fields, not their keys, plus comments.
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
        WHERE f.type IN ('text', 'integer', 'real')) AS field_values,
    (SELECT group_concat(c.body, ' ')
        FROM comments c
        WHERE c.entity_type = 'item' AND c.entity_id = i.id) AS comments
FROM items i;

CREATE VIRTUAL TABLE item_search USING fts5 (
    name, description, tags, field_values, comments,
    tokenize = 'unicode61 remove_diacritics 2'
);

-- Weight name and tags above descriptions and unbounded comment logs.
INSERT INTO item_search (item_search, rank)
VALUES ('rank', 'bm25(10.0, 1.0, 5.0, 2.0, 0.5)');

INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
SELECT id, name, description, tags, field_values, comments FROM item_documents;

CREATE TRIGGER items_search_insert AFTER INSERT ON items BEGIN
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents WHERE id = new.id;
END;

CREATE TRIGGER items_search_update AFTER UPDATE OF name, description, extra ON items
WHEN new.name <> old.name OR new.description <> old.description OR new.extra <> old.extra
BEGIN
    DELETE FROM item_search WHERE rowid = old.id;
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents WHERE id = new.id;
END;

CREATE TRIGGER items_search_delete AFTER DELETE ON items BEGIN
    DELETE FROM item_search WHERE rowid = old.id;
END;

CREATE TRIGGER item_tags_search_insert AFTER INSERT ON item_tags BEGIN
    DELETE FROM item_search WHERE rowid = new.item_id;
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents WHERE id = new.item_id;
END;

-- Also fires when deleting a tag or an item cascades here.
CREATE TRIGGER item_tags_search_delete AFTER DELETE ON item_tags BEGIN
    DELETE FROM item_search WHERE rowid = old.item_id;
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents WHERE id = old.item_id;
END;

CREATE TRIGGER tags_search_rename AFTER UPDATE OF name ON tags
WHEN new.name <> old.name
BEGIN
    DELETE FROM item_search
    WHERE rowid IN (SELECT item_id FROM item_tags WHERE tag_id = new.id);
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents
    WHERE id IN (SELECT item_id FROM item_tags WHERE tag_id = new.id);
END;

CREATE TRIGGER comments_search_insert AFTER INSERT ON comments
WHEN new.entity_type = 'item'
BEGIN
    DELETE FROM item_search WHERE rowid = new.entity_id;
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents WHERE id = new.entity_id;
END;

CREATE TRIGGER comments_search_update AFTER UPDATE OF body ON comments
WHEN new.entity_type = 'item' AND new.body <> old.body
BEGIN
    DELETE FROM item_search WHERE rowid = new.entity_id;
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents WHERE id = new.entity_id;
END;

CREATE TRIGGER comments_search_delete AFTER DELETE ON comments
WHEN old.entity_type = 'item'
BEGIN
    DELETE FROM item_search WHERE rowid = old.entity_id;
    INSERT INTO item_search (rowid, name, description, tags, field_values, comments)
    SELECT id, name, description, tags, field_values, comments FROM item_documents WHERE id = old.entity_id;
END;

-- Defense-in-depth cleanup alongside the service layer for polymorphic targets.
CREATE TRIGGER items_comments_delete AFTER DELETE ON items BEGIN
    DELETE FROM comments WHERE entity_type = 'item' AND entity_id = old.id;
END;

CREATE TRIGGER locations_comments_delete AFTER DELETE ON locations BEGIN
    DELETE FROM comments WHERE entity_type = 'location' AND entity_id = old.id;
END;
