CREATE TABLE engine_reading_windows (
    engine TEXT NOT NULL,
    grp TEXT NOT NULL,
    used_pct REAL NOT NULL,
    resets_at INTEGER NOT NULL,
    window_secs INTEGER NOT NULL
);
