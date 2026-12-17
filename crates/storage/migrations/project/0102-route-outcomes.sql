-- AR3: how each (engine, model) fared per work class, and until when a pair's quota is spent.
CREATE TABLE route_outcomes (
    engine TEXT NOT NULL,
    model TEXT NOT NULL,
    class TEXT NOT NULL,
    passes INTEGER NOT NULL DEFAULT 0,
    runs INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (engine, model, class)
);
CREATE TABLE route_exhausted (
    engine TEXT NOT NULL,
    model TEXT NOT NULL,
    until INTEGER NOT NULL,
    PRIMARY KEY (engine, model)
);
