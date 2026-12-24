-- C7707f, C7707g: the words of each Work order an Agent took, kept after it leaves the Rail. Agents that took one ask share its `ask` key.
CREATE TABLE order_asks (revision INTEGER PRIMARY KEY, agent TEXT NOT NULL, ask TEXT NOT NULL);
CREATE INDEX order_asks_ask ON order_asks(ask, revision);
CREATE INDEX order_asks_agent ON order_asks(agent, revision);
CREATE VIRTUAL TABLE orders_fts USING fts5(name, title, ask, tokenize='unicode61 remove_diacritics 2', prefix='1 2 3');
CREATE VIRTUAL TABLE details_fts USING fts5(details, tokenize='unicode61 remove_diacritics 2', prefix='1 2 3');
CREATE TRIGGER order_asks_insert AFTER INSERT ON instruction_revisions WHEN json_extract(new.work, '$.kind') = 'work' BEGIN
    INSERT INTO orders_fts(rowid, name, title, ask)
    SELECT new.revision, name, json_extract(new.work, '$.title'), json_extract(new.work, '$.ask') FROM nodes WHERE id = CAST(new.agent AS INTEGER);
    INSERT INTO details_fts(rowid, details)
    SELECT new.revision, spawn_prompt FROM nodes
    WHERE id = CAST(new.agent AS INTEGER) AND spawn_prompt <> '' AND NOT EXISTS(SELECT 1 FROM order_asks WHERE agent = new.agent);
    INSERT INTO order_asks VALUES (new.revision, new.agent,
        length(json_extract(new.work, '$.ask')) || ':' || substr(json_extract(new.work, '$.ask'), 1, 100) || substr(json_extract(new.work, '$.ask'), -60));
END;
CREATE TRIGGER orders_fts_rename AFTER UPDATE OF name ON nodes WHEN old.name IS NOT new.name BEGIN
    UPDATE orders_fts SET name = new.name WHERE rowid IN (SELECT revision FROM order_asks WHERE agent = CAST(new.id AS TEXT));
END;
INSERT INTO order_asks
SELECT revision, agent, length(json_extract(work, '$.ask')) || ':' || substr(json_extract(work, '$.ask'), 1, 100) || substr(json_extract(work, '$.ask'), -60)
FROM instruction_revisions WHERE json_extract(work, '$.kind') = 'work';
INSERT INTO orders_fts(rowid, name, title, ask)
SELECT r.revision, coalesce(n.name, s.name, json_extract(r.work, '$.title'), ''), json_extract(r.work, '$.title'), json_extract(r.work, '$.ask')
FROM instruction_revisions r
LEFT JOIN nodes n ON n.id = CAST(r.agent AS INTEGER)
LEFT JOIN message_sender_names s ON s.agent = r.agent
WHERE json_extract(r.work, '$.kind') = 'work';
INSERT INTO details_fts(rowid, details)
SELECT revision, substr(prompt, 1, iif(instr(prompt, char(10, 10) || 'When done, call `message_report`') > 0, instr(prompt, char(10, 10) || 'When done, call `message_report`') - 1, length(prompt)))
FROM (SELECT d.revision, substr(d.text, instr(d.text, char(10, 10) || 'Details:' || char(10)) + 11) AS prompt
      FROM instruction_deliveries d JOIN order_asks a ON a.revision = d.revision
      WHERE d.id = (SELECT min(id) FROM instruction_deliveries WHERE revision = d.revision AND first = 1)
        AND instr(d.text, char(10, 10) || 'Details:' || char(10)) > 0);

-- C7707j: the Messages roundup did not write itself.
CREATE VIEW said AS SELECT id, body FROM messages WHERE json_extract(from_actor, '$.id') IS NOT 'rupd';
CREATE VIRTUAL TABLE said_fts USING fts5(body, content='said', content_rowid='id', tokenize='unicode61 remove_diacritics 2', prefix='1 2 3');
CREATE TRIGGER said_fts_insert AFTER INSERT ON messages WHEN json_extract(new.from_actor, '$.id') IS NOT 'rupd' BEGIN
    INSERT INTO said_fts(rowid, body) VALUES (new.id, new.body);
END;
CREATE TRIGGER said_fts_delete AFTER DELETE ON messages WHEN json_extract(old.from_actor, '$.id') IS NOT 'rupd' BEGIN
    INSERT INTO said_fts(said_fts, rowid, body) VALUES ('delete', old.id, old.body);
END;
CREATE TRIGGER said_fts_update AFTER UPDATE OF body ON messages WHEN json_extract(old.from_actor, '$.id') IS NOT 'rupd' BEGIN
    INSERT INTO said_fts(said_fts, rowid, body) VALUES ('delete', old.id, old.body);
    INSERT INTO said_fts(rowid, body) VALUES (new.id, new.body);
END;
INSERT INTO said_fts(said_fts) VALUES ('rebuild');
