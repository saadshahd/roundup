-- R8883d: the Message that carries a first order, from the moment it is stored.
ALTER TABLE instruction_deliveries ADD COLUMN stored INTEGER;
CREATE TRIGGER instruction_message_stored AFTER INSERT ON messages
WHEN json_extract(NEW.from_actor, '$.id') = 'rupd' BEGIN
 UPDATE instruction_deliveries SET stored=NEW.id
 WHERE id=(SELECT d.id FROM instruction_revisions r JOIN instruction_deliveries d ON d.revision=r.revision
 WHERE r.agent=NEW.to_id AND d.first=1 AND d.state='prepared' AND d.stored IS NULL
 AND d.attempt=CAST(NEW.receiver_attempt AS TEXT)
 AND (NEW.body=d.text OR substr(NEW.body,1,length(d.text)+20)=d.text || char(10) || char(10) || '<roundup-context>' || char(10))
 ORDER BY d.id LIMIT 1);
END;
UPDATE instruction_deliveries SET stored = (SELECT m.id FROM instruction_revisions r JOIN messages m ON m.to_id=r.agent
 WHERE r.revision=instruction_deliveries.revision AND json_extract(m.from_actor, '$.id')='rupd'
 AND CAST(m.receiver_attempt AS TEXT)=instruction_deliveries.attempt
 AND (m.body=instruction_deliveries.text OR substr(m.body,1,length(instruction_deliveries.text)+20)=instruction_deliveries.text || char(10) || char(10) || '<roundup-context>' || char(10))
 ORDER BY m.id LIMIT 1)
WHERE first=1 AND state='prepared' AND message IS NULL;
