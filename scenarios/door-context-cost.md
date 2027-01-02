# A Door's context grows only by what it must read (AX13312)

Module: `crates/rupd` (`evidence.rs`, `result_instructions`), `crates/rup` (`src/mcp/`), `crates/messages` (pushes) and `crates/contracts`. Terms: Door, Agent, Order, Report, Digest, Wake request (`GLOSSARY.md`). Specification for [#13312](https://github.com/saadshahd/roundup/issues/13312), the `[AX]` part: a Door that ran 7 children one after another filled its context with the order of each child, returned up to three times, and with notices that needed no action. Ids: AX13312a to AX13312c.

Not specified here: watching the Door's context, showing it on the Rail, and compacting the Door or handing over to a fresh one by itself. CC10 (`scenarios/cost-cut.md`, owner, 2026-12-23, #12199: "yes, delete automatic handover") says the Daemon hands no Agent off for its size and changes no compaction setting; a new scenario waits for the owner's answer on #13312.

## Checks on main

1. `crates/rupd/src/evidence.rs`, `result_progress`: `Progress` holds `instructions` (every revision and delivery, and `current`) and each report.
2. `crates/contracts/src/declarations.rs`, the `message.progress` and `agent.spawn` rows: the tools a Door calls; `agent.spawn` returns the child's whole Rail row.
3. `scenarios/door-turn-cost.md`, **DTC2**, **DTC4**: which notes about a child wake a Door, and one catch-up note per Stop.

## Scenarios

**AX13312a `message_progress` returns the report, not the order, unless asked.** Narrows `message.progress`. Given a child with an order, revisions and deliveries and one accepted report, when a Door calls `message_progress` with no `order` flag, then the result holds each report with its confidence, caveats and check, and whether it is current, and holds no `revisions`, no `deliveries` and no order text, so the order the Door sent appears nowhere in it. When it calls with `order: true`, then the result is what it is on `main`, the order once and each delivery once. The tool description says what the default leaves out and how to ask for it. A call naming an unknown Agent fails as before. Tests: `ax13312a_progress_without_order_holds_no_order_text` and `ax13312a_progress_with_order_holds_it_once` in `crates/rupd/tests/`, real Daemon, fake `claude`, reading the result through public RPC.

**AX13312b `agent_spawn` returns the child's id, name, status and link.** Narrows `agent.spawn`. Given a Door that calls `agent_spawn` with an order and a `prompt`, then the tool's result holds the child's `id`, `name`, Status and link, and none of the `ask`, `done`, `limits` or `prompt` text the caller sent; the child's row in the Rail read and `message_progress` with `order: true` (AX13312a) still hold them. An `agent.spawn` refused as before (`INVALID_PARAMS`, AX11817) starts no Agent. Tests: `ax13312b_a_spawn_result_holds_no_order_text` and `ax13312b_the_order_is_still_read_through_progress` in `crates/rup/tests/`, in-process Daemon, no real `claude`.

**AX13312c a finished child costs its Door one notice.** Narrows DTC2 and DTC4 (`scenarios/door-turn-cost.md`). Given a Door and a child whose finish the Door was already told by a waking note (its report or end note, a question it sent, or a Wake request firing), when a later `[digest]` of that same finish arrives (the Kind moving from `idle` to `done`, or the same `needs-you` question), then it is not written and starts no turn; the Rail shows the child's Kind as before. Given a child that moves from `idle` to `done` with no new report, question or error, then no note is written for it. A finish not yet told (no waking note, no Wake request) still wakes once, as DTC2 says, and a later fact (a new question, an `error`, a later report) still wakes once. Tests: `ax13312c_a_finished_child_wakes_its_door_once` and `ax13312c_idle_to_done_writes_no_note` and `ax13312c_a_later_question_still_wakes` in `crates/rupd/tests/`, real Daemon, fake `claude`, counting turns in the Door's transcript as DTC3 does.

Observer (policy): `cargo nextest run -p rupd -p rup ax13312`; exit 0 means every then-clause holds.
