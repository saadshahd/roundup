CREATE INDEX IF NOT EXISTS messages_replies ON messages(id) WHERE reply_to IS NOT NULL;
