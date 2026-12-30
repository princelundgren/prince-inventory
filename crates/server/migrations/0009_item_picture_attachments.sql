ALTER TABLE items ADD COLUMN picture_attachment_id INTEGER
    REFERENCES attachments (id) ON DELETE SET NULL;
CREATE INDEX items_picture_attachment_id ON items (picture_attachment_id);

-- A photo used to hide the picture, which now hides the photo: keep what each item shows.
UPDATE items SET picture = NULL
WHERE picture IS NOT NULL AND EXISTS (
    SELECT 1 FROM attachments a
    WHERE a.entity_type = 'item' AND a.entity_id = items.id
        AND lower(trim(CASE WHEN instr(a.mime_type, ';') > 0
            THEN substr(a.mime_type, 1, instr(a.mime_type, ';') - 1)
            ELSE a.mime_type END))
        IN ('image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif')
);
