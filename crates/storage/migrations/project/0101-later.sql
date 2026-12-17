-- RLT1: whether the user moved a root node out of the active Rail sections; 0 by default.
ALTER TABLE nodes ADD COLUMN later INTEGER NOT NULL DEFAULT 0;
