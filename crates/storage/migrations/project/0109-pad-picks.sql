-- PK14: the picks a Pad's blocks hold, outside its text; PK14's need the picks cleared.
ALTER TABLE pads ADD COLUMN picks TEXT;
ALTER TABLE pads ADD COLUMN pick_need TEXT;
