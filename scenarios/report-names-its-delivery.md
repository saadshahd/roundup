# A child's final report is accepted against its current Work order (RN10730)

Module: `crates/rupd` (`evidence.rs`, `submitted_delivery`). Ids: RN10730a, RN10730b. Acceptance for [#10730](https://github.com/saadshahd/roundup/issues/10730). Adds no RPC method, contract type or domain term.

## Checks on main

1. `crates/rupd/src/evidence.rs`, `submitted_delivery`: the `CONFLICT` "report does not name a submitted instruction in this Attempt" that RN10730a narrows.
2. `scenarios/lean-child-start.md`, heading **LC30**: the report of a relaunched Job child, which keeps its instruction.
3. `scenarios/report-survives-failure.md`, heading **RS9995a**: a report is never a Message to the Door.

## Scenarios

**RN10730a a child's final report is accepted against its current Work order.** Found by #10730: twice on 2026-12-18 a child finished its Work order and `message_report` was refused with `CONFLICT` "report does not name a submitted instruction in this Attempt" (deliveries 3829 and 3906; the second Agent had taken over a stopped Agent's PR), so it fell back to `message_send` and its Door could not run `agent_check_report`. Given a child whose current Work order is open and whose `message.report` names a delivery that is the spawn prompt of its Agent or the instruction of an Attempt handed off to it, and that delivery is `submitted` though its Attempt is not the child's current Attempt, then the report is accepted and recorded against that Work order's delivery and revision: the Door sees it, `agent_check_report` can run on it, and the Work order closes as for any report (LC30). The same report keyed twice replays the first (idempotent by `key`). A delivery that is not submitted, belongs to another Agent, or answers no open Work order of the child is still `CONFLICT`, and nothing is stored. Tests: `rn10730a_a_report_naming_the_spawn_prompt_is_accepted_after_a_new_attempt` and `rn10730a_a_report_naming_a_handed_off_instruction_is_accepted` in `crates/rupd/tests/rn10730_report_delivery.rs`, over an in-process Daemon and the fake `claude`; `rn10730a_an_unsubmitted_or_foreign_delivery_is_still_refused` for the refusals.

**RN10730b a refused report names the delivery it expected.** Given a `message.report` that is refused with `CONFLICT` because its delivery cannot carry a report, then the error text names the delivery id the child's current Work order expects (`expected delivery <id>`), or says the child has no open Work order, so the child retries with the right id and never falls back to `message_send` for want of it. Test: `rn10730b_a_refused_report_names_the_expected_delivery` in `crates/rupd/tests/rn10730_report_delivery.rs`.

Observer (policy): `cargo nextest run -p rupd rn10730`; exit 0 means every then-clause holds. Whether the Attempt mismatch comes from a relaunch, a takeover or a stale delivery id is the implementing PR's finding; it names the cause in its body.
