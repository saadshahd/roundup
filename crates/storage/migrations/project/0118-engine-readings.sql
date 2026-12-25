CREATE TABLE engine_readings (
    engine TEXT NOT NULL,
    grp TEXT NOT NULL,
    remaining_pct REAL NOT NULL,
    resets_at INTEGER NOT NULL,
    cost_weight REAL NOT NULL,
    burn_ratio REAL NOT NULL,
    window_secs INTEGER NOT NULL,
    read_at INTEGER NOT NULL,
    PRIMARY KEY (engine, grp)
);
