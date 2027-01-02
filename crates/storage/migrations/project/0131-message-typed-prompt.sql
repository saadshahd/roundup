-- TG18: a prompt written straight into a Terminal is saved before its first key, until its caller reads the answer.
CREATE TABLE message_typed_prompt (
    from_actor TEXT NOT NULL,
    to_id TEXT NOT NULL,
    body TEXT NOT NULL,
    at INTEGER NOT NULL,
    receiver_attempt INTEGER NOT NULL,
    receiver_revision INTEGER NOT NULL,
    taken INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (from_actor, to_id, body)
);
