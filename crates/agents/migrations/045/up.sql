-- WHC2: a handed entry has an "after" the Workstream keeps; its checkout and order decide how parts merge.
ALTER TABLE workstream_changes RENAME TO workstream_changes_old;
CREATE TABLE workstream_changes (
    workstream_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    agent_name TEXT NOT NULL,
    repo TEXT NOT NULL,
    path TEXT NOT NULL,
    before_blob TEXT,
    after_blob TEXT,
    pending_blob TEXT,
    pending INTEGER NOT NULL DEFAULT 0,
    too_large INTEGER NOT NULL DEFAULT 0,
    added INTEGER,
    removed INTEGER,
    handed INTEGER NOT NULL DEFAULT 0,
    checkout TEXT NOT NULL DEFAULT '',
    first_seq INTEGER NOT NULL DEFAULT 0,
    last_seq INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (workstream_id, agent_id, repo, path, checkout)
);
INSERT INTO workstream_changes
    (workstream_id,agent_id,agent_name,repo,path,before_blob,after_blob,pending_blob,pending,too_large,added,removed)
    SELECT workstream_id,agent_id,agent_name,repo,path,before_blob,after_blob,pending_blob,pending,too_large,added,removed
    FROM workstream_changes_old;
DROP TABLE workstream_changes_old;
CREATE TABLE workstream_changes_filled (done INTEGER PRIMARY KEY CHECK (done = 1));
