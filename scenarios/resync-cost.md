# A Rail change settles only the receivers with something left (OC11664)

Module: `crates/messages` (`src/resync.rs`, `src/store/receivers.rs`, a shared statement-count test helper). Ids: OC11664a–OC11664b. Work order: [#11664](https://github.com/saadshahd/roundup/issues/11664) (extends OC8721's class, `scenarios/message-sweep-cost.md`). Terms: Message, Rail, Receiver, Daemon (`GLOSSARY.md`). Principles: P10 (one idle batch). Rule 7 holds.

Every `rail.changed` runs `try_resync`, which reads all message receivers, 831 on the owner's store of which 806 are gone, and runs 5,642 statements. The cost grows with history, not with the change. The fix selects in SQL only the receivers with something left to settle. A payload on `RailChanged` naming the changed ids would go further but is a contract change this filter does not need.

**OC11664a a Rail change costs what is owed, not what is stored.** Given a store with 0 gone receivers and a store with 1,000 gone receivers (each ended, no pending Message, no open restart or flight), and the same Rail, when one `rail.changed` runs the resync on each, then both run the same number of SQL statements, counted by rusqlite's `trace` on the store connection through one shared helper that runs a handler at 0 and 1,000 history rows and compares the counts. Test: `oc11664a_a_rail_change_costs_the_same_with_a_thousand_gone_receivers` (`crates/messages`).

**OC11664b a receiver with something left is still settled.** Given a receiver absent from the Rail that is not yet gone (a live generation, a pending Message, an open restart or a flight to it), when `rail.changed` runs the resync, then it is ended as `Gone` exactly as before, and a receiver already gone is left untouched. Test: `oc11664b_a_receiver_missing_from_the_rail_is_still_ended` (`crates/messages`).

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p messages -E 'test(oc11664)'` | exit 0, OC11664a–b selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
