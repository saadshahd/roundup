-- PA12: when a root Pad was last used (made, needed, unkept or read by the user), in ms.
ALTER TABLE pads ADD COLUMN used_at INTEGER NOT NULL DEFAULT 0;
UPDATE pads SET used_at = CAST(strftime('%s', 'now') AS INTEGER) * 1000;

-- PA12: an old root Pad's clear is a fourth deletion cause, restorable like the others.
DROP TRIGGER pad_source_created;
DROP TRIGGER pad_source_removed;
DROP TRIGGER pad_publications_revoked;
CREATE TABLE pad_sources_expired (
    incarnation INTEGER PRIMARY KEY AUTOINCREMENT,
    pad_key TEXT UNIQUE,
    deletion TEXT CHECK (deletion IN ('user', 'cleanup', 'settled', 'expired')),
    CHECK ((pad_key IS NOT NULL AND deletion IS NULL)
        OR (pad_key IS NULL AND deletion IS NOT NULL))
);
INSERT INTO pad_sources_expired SELECT incarnation, pad_key, deletion FROM pad_sources;
DROP TABLE pad_sources;
ALTER TABLE pad_sources_expired RENAME TO pad_sources;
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

-- PA14: a Made record that points at a Pad leaves with it and returns with `pad.restore`.
ALTER TABLE deliverables ADD COLUMN left_with_pad INTEGER;
CREATE TRIGGER pad_made_records_leave AFTER UPDATE OF deletion ON pad_sources
WHEN NEW.deletion IS NOT NULL AND OLD.deletion IS NULL BEGIN
    UPDATE deliverables SET removed = 1, left_with_pad = NEW.incarnation
    WHERE removed = 0
      AND json_extract(record, '$.target.kind') = 'pad'
      AND json_extract(record, '$.target.incarnation') = CAST(NEW.incarnation AS TEXT);
END;
CREATE TRIGGER pad_made_records_return AFTER UPDATE OF deletion ON pad_sources
WHEN NEW.deletion IS NULL AND OLD.deletion IS NOT NULL BEGIN
    UPDATE deliverables SET removed = 0, left_with_pad = NULL
    WHERE left_with_pad = NEW.incarnation;
END;
UPDATE deliverables SET removed = 1
WHERE removed = 0
  AND json_extract(record, '$.target.kind') = 'pad'
  AND CAST(json_extract(record, '$.target.incarnation') AS INTEGER) IN
      (SELECT incarnation FROM pad_sources WHERE deletion IS NOT NULL);

-- PA12: the latest Expired clear sits in `pad_settle_clears` under the empty Workstream.
