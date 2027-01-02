-- TG20: where the conversation file ended before a Message was first typed, so its text after that says the Engine took it.
ALTER TABLE message_typed_prompt ADD COLUMN transcript TEXT;
ALTER TABLE message_typed_prompt ADD COLUMN transcript_bytes INTEGER;
CREATE TABLE message_typed_after (
    message_id INTEGER PRIMARY KEY,
    transcript TEXT NOT NULL,
    transcript_bytes INTEGER NOT NULL,
    by_hand INTEGER NOT NULL DEFAULT 0
);
