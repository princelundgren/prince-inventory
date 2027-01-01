-- The item-list filters a person pinned as buttons, as a JSON list; NULL if they never chose.
ALTER TABLE users ADD COLUMN filter_buttons TEXT;
