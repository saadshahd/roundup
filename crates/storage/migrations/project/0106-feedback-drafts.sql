CREATE TABLE feedback_drafts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  tool TEXT NOT NULL,
  text TEXT NOT NULL,
  issue INTEGER
);
CREATE TABLE feedback_keys (
  key TEXT PRIMARY KEY,
  tool TEXT NOT NULL,
  draft INTEGER NOT NULL
);
CREATE INDEX feedback_keys_draft ON feedback_keys(draft);
CREATE TABLE feedback_calls (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  draft INTEGER NOT NULL,
  time INTEGER NOT NULL,
  agent TEXT NOT NULL,
  error TEXT NOT NULL,
  input TEXT NOT NULL
);
CREATE INDEX feedback_calls_draft ON feedback_calls(draft);
CREATE INDEX feedback_calls_agent ON feedback_calls(agent);
CREATE TABLE feedback_notes (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  draft INTEGER NOT NULL,
  time INTEGER NOT NULL,
  agent TEXT NOT NULL,
  text TEXT NOT NULL
);
CREATE INDEX feedback_notes_draft ON feedback_notes(draft);
CREATE INDEX feedback_notes_agent ON feedback_notes(agent);
