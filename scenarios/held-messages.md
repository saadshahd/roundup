# A held Message costs one row (HM1)

Module: `crates/messages`, `crates/storage`. Terms: Message, Attempt, Daemon (`GLOSSARY.md`).

**HM1 a retry reuses the delivery row.** Given a Message the Daemon holds and retries every 5 s, when it is retried, then no delivery row is added while its row for that Attempt is still unconfirmed, and finding that row reads no other Message's rows. Rows already written stay as they are. Test: `hm1_a_waiting_message_keeps_one_delivery_row_however_often_it_is_retried`.
