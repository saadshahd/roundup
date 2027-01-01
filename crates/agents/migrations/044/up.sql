-- WHC1: what a Workstream's Agents changed, as git blob ids kept by refs/roundup/changes/<workstream id>.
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
    PRIMARY KEY (workstream_id, agent_id, repo, path)
);
