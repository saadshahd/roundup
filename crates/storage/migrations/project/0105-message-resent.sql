-- TG10: a typed Message left in flight with no receipt record is typed again once; this row marks
-- that it was, so it is never typed a third time.
CREATE TABLE IF NOT EXISTS message_resent (message_id INTEGER PRIMARY KEY);
