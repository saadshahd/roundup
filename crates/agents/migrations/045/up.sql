-- WHC2: a handed entry has an "after" the Workstream keeps; its checkout and order decide how parts merge.
ALTER TABLE workstream_changes ADD COLUMN handed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workstream_changes ADD COLUMN checkout TEXT NOT NULL DEFAULT '';
ALTER TABLE workstream_changes ADD COLUMN first_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workstream_changes ADD COLUMN last_seq INTEGER NOT NULL DEFAULT 0;
CREATE TABLE workstream_changes_filled (done INTEGER PRIMARY KEY CHECK (done = 1));
