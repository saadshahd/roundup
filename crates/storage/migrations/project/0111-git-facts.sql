CREATE TABLE git_facts (
    kind TEXT NOT NULL, a TEXT NOT NULL, b TEXT NOT NULL, value TEXT NOT NULL,
    used INTEGER NOT NULL, PRIMARY KEY (kind, a, b)
) WITHOUT ROWID;
CREATE INDEX git_facts_used ON git_facts (used);
