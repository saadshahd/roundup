-- Rows put away (RPA2, RPA6): settled, the time a snooze ends and the time it last ended.
ALTER TABLE nodes ADD COLUMN settled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN later_until INTEGER;
ALTER TABLE nodes ADD COLUMN returned_at INTEGER;
