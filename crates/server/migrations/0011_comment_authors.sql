ALTER TABLE comments ADD COLUMN author_id INTEGER REFERENCES users (id);
UPDATE comments SET author_id = (SELECT id FROM users WHERE id = 1);
