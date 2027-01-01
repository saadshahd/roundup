CREATE INDEX IF NOT EXISTS messages_sender_kind ON messages(json_extract(from_actor, '$.id'), kind, id);
CREATE INDEX IF NOT EXISTS messages_reply_to ON messages(reply_to) WHERE reply_to IS NOT NULL;
