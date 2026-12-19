-- ES8859c: a send ranks its Message by the highest rank held, checks the Receiver's last Message of
-- the attempt for a repeat, and a delivery reads the Digests already given. Without these indexes
-- each of them walks the whole Message history, so a Project's sends slow as it ages.
CREATE INDEX IF NOT EXISTS messages_rank ON messages(rank);
CREATE INDEX IF NOT EXISTS messages_receiver ON messages(to_id, receiver_attempt);
CREATE INDEX IF NOT EXISTS messages_digest ON messages(to_id) WHERE json_extract(payload, '$.Digest') IS NOT NULL;
