-- SB8: a Board item is its Excalidraw element, stored as JSON the Daemon never reads, so every
-- drawing round-trips unchanged. `board_items` (0096) stays for the previous build (MG2) and is
-- no longer read: its items are pre-release data and are not carried over.
CREATE TABLE board_elements (
    home TEXT NOT NULL,
    id TEXT NOT NULL,
    owner TEXT NOT NULL,
    element TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    locked_by TEXT,
    locked_at INTEGER,
    PRIMARY KEY (home, id)
) WITHOUT ROWID;
