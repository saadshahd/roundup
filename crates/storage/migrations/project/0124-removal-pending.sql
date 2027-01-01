CREATE TABLE IF NOT EXISTS rail_removal_pending (
 operation TEXT NOT NULL,
 id TEXT NOT NULL,
 terminal TEXT,
 worktree TEXT,
 PRIMARY KEY(operation,id)
);
