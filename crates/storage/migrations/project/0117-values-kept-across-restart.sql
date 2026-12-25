ALTER TABLE nodes ADD COLUMN facts TEXT;
CREATE TABLE extension_answers (dir TEXT PRIMARY KEY, answer TEXT NOT NULL);
