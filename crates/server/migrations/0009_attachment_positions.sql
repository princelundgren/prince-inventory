-- The place of an item's picture among its pictures. NULL comes after every number.
ALTER TABLE attachments ADD COLUMN position INTEGER;
