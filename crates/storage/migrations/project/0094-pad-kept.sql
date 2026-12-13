-- PA9: a kept Pad stays when its Workstream settles.
ALTER TABLE pads ADD COLUMN kept INTEGER NOT NULL DEFAULT 0;

-- PA10: a settled Workstream's clear is a third deletion cause, restorable like the user's own.
DROP TRIGGER pad_source_created;
DROP TRIGGER pad_source_removed;
CREATE TABLE pad_sources_settled (
    incarnation INTEGER PRIMARY KEY AUTOINCREMENT,
    pad_key TEXT UNIQUE,
    deletion TEXT CHECK (deletion IN ('user', 'cleanup', 'settled')),
    CHECK ((pad_key IS NOT NULL AND deletion IS NULL)
        OR (pad_key IS NULL AND deletion IS NOT NULL))
);
INSERT INTO pad_sources_settled SELECT incarnation, pad_key, deletion FROM pad_sources;
DROP TABLE pad_sources;
ALTER TABLE pad_sources_settled RENAME TO pad_sources;
CREATE TRIGGER pad_source_created AFTER INSERT ON pads
WHEN NOT EXISTS (SELECT 1 FROM pad_sources WHERE pad_key=NEW.key) BEGIN
    INSERT INTO pad_sources(pad_key) VALUES(NEW.key);
END;
CREATE TRIGGER pad_source_removed AFTER DELETE ON pads BEGIN
    UPDATE pad_sources SET pad_key = NULL, deletion = 'cleanup' WHERE pad_key = OLD.key;
END;
CREATE TRIGGER pad_publications_revoked AFTER UPDATE OF deletion ON pad_sources
WHEN NEW.deletion = 'user' BEGIN
    UPDATE deliverables SET access_revoked = 1
    WHERE json_extract(record, '$.target.kind') = 'pad'
      AND json_extract(record, '$.target.incarnation') = CAST(NEW.incarnation AS TEXT);
END;

-- PA11: the latest settle clear of each Workstream, for the Pads tab's Undo line.
CREATE TABLE pad_settle_clears (
    workstream TEXT PRIMARY KEY NOT NULL,
    at INTEGER NOT NULL,
    kept INTEGER NOT NULL,
    pads TEXT NOT NULL
);
