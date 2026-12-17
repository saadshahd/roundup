-- NSZ1: the wall-clock time in ms until which an Agent's needs-you ask is snoozed.
ALTER TABLE nodes ADD COLUMN snoozed_until INTEGER;
