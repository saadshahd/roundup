# A second report on one delivery takes a new key (RK11532)

Module: `crates/messages` (`evidence.rs`, `record_result`) and `crates/agents` (`rail/report_hint.rs`). Ids: RK11532a, RK11532b. Acceptance for [#11532](https://github.com/saadshahd/roundup/issues/11532). Adds no RPC method, contract type or domain term (rule 4).

## Checks on main

1. `crates/messages/src/evidence.rs`, `record_result`: the `CONFLICT` "report key already names another result" that RK11532a narrows.
2. `crates/agents/src/rail/report_hint.rs`: the hint that offers `report-{delivery}` as the key, which RK11532b narrows.
3. `scenarios/replacement-agent-handoff.md`, heading **RAH2**: a key reused by one Agent with other bytes is still refused.

## Scenarios

**RK11532a a refused key names the report that holds it and the way out.** Found by #11532: Agent 699 sent its Final report under `report-7260`, the key the hint offers for delivery 7260, after an earlier report under that key, and `message.report` returned `CONFLICT` "report key already names another result" with nothing said about which report or what to send. Given an Agent that recorded a Result report under key `k` and then calls `message.report` with `k` and other bytes, then the call is still refused `CONFLICT` and nothing is stored (RAH2), and the error text names the key, the id of the report that holds it and says to send the report again under a new key. The same bytes under `k` still replay the first report. Test: `rk11532a_a_refused_key_names_its_report_and_a_new_key` in `crates/rupd/tests/rk11532_report_key_reuse.rs`, over an in-process Daemon and the fake `claude`.

**RK11532b the report hint says a later report takes a new key.** Given the report hint an Agent's first prompt carries, then it still offers `report-<delivery>` for the first report and states that a later report on the same delivery takes another key, such as `report-<delivery>-2`, so a corrected Final report is accepted and recorded after the first without a refusal. Test: `rk11532b_the_hint_offers_a_fresh_key_for_a_later_report` in `crates/agents/src/rail/report_hint.rs`, plus `rk11532b_a_later_report_under_a_new_key_is_recorded` in `crates/rupd/tests/rk11532_report_key_reuse.rs` (both reports readable by the Door, the later one current).

Observer (policy): `cargo nextest run -p rupd rk11532` and `cargo nextest run -p agents rk11532`; exit 0 means every then-clause holds.
