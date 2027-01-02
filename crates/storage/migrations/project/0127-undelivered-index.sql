CREATE INDEX IF NOT EXISTS instruction_deliveries_undelivered ON instruction_deliveries(id, revision)
    WHERE state IN ('refused','uncertain') AND cause IS NOT NULL;
