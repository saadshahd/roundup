-- PA1: what an Agent wants of the user on a Pad, as JSON; NULL when nothing waits.
ALTER TABLE pads ADD COLUMN need TEXT;
