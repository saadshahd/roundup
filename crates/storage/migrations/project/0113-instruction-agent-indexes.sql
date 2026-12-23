CREATE INDEX IF NOT EXISTS instruction_revisions_agent ON instruction_revisions(agent);
CREATE INDEX IF NOT EXISTS instruction_deliveries_revision ON instruction_deliveries(revision);
