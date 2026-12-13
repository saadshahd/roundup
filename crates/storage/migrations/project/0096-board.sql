-- BD1: one Board per Workstream, keyed by the Workstream's Rail id. Shape ids are caller-chosen
-- and unique per Board; a duplicate `add` is CONFLICT, never a silent overwrite.
CREATE TABLE board_shapes (
    home TEXT NOT NULL,
    id TEXT NOT NULL,
    kind TEXT NOT NULL,
    owner TEXT NOT NULL,
    x REAL NOT NULL,
    y REAL NOT NULL,
    geometry TEXT NOT NULL,
    text TEXT,
    created_at INTEGER NOT NULL,
    locked_by TEXT,
    locked_at INTEGER,
    PRIMARY KEY (home, id)
) WITHOUT ROWID;

CREATE TABLE board_revisions (
    home TEXT PRIMARY KEY,
    revision INTEGER NOT NULL
) WITHOUT ROWID;
