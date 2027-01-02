ALTER TABLE items ADD COLUMN code TEXT;
CREATE UNIQUE INDEX items_code ON items(code);
