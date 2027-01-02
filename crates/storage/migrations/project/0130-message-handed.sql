-- CH8: a hand-over outlives the Daemon that made it: which Stop took the Message, and where the Engine would write it down.
CREATE TABLE message_handed (
    message_id INTEGER PRIMARY KEY,
    attempt INTEGER NOT NULL,
    turn TEXT NOT NULL,
    asked_at INTEGER NOT NULL,
    transcript TEXT,
    transcript_bytes INTEGER
);
