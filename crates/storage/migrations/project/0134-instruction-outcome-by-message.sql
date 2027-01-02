-- R8883i: a Message carried to a later Attempt still answers for the delivery it was made for.
DROP TRIGGER instruction_message_outcome;
CREATE TRIGGER instruction_message_outcome AFTER UPDATE OF status ON messages
 WHEN NEW.status IN ('delivered','dropped') BEGIN
 UPDATE instruction_deliveries SET state=CASE NEW.status WHEN 'delivered' THEN 'submitted' ELSE 'refused' END
 WHERE (message=NEW.id OR (revision=(SELECT revision FROM instruction_revisions WHERE message=NEW.id)
 AND attempt=CAST(NEW.receiver_attempt AS TEXT)))
 AND (state='uncertain' OR (state='prepared' AND NEW.status='delivered'))
 AND NOT (first IS 1 AND NEW.reason IS 'repeat of last inbox entry');
END;
