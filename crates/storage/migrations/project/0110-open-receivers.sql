-- RC8901l: each Rail change reads the receivers a removal has not ended. Without this index it
-- walks every Agent the Project ever had. The bound is the closed revision a removal writes.
CREATE INDEX IF NOT EXISTS receiver_generations_open ON receiver_generations(id) WHERE closed_revision < 9223372036854775807;
