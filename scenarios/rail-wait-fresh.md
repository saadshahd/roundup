# A Rail row's waits stay true when their cause changes (RWE1–RWE3)

Module: `crates/agents` (`src/rail_view.rs`, `src/waits.rs`), `crates/rupd` (`src/waits.rs`, `tests/`), `apps/desktop/src` (`state/rail.ts`). Ids: RWE1–RWE3. Work order: [#12348](https://github.com/saadshahd/roundup/issues/12348), key `issue-12348` (refs #12254, #12255). Terms: Rail, Wait, Todo blocker, Agent, Door (`GLOSSARY.md`). Builds on AW1 (`scenarios/agent-waits.md`), A33 (`scenarios/agents.md`), RT8881b and RT8881f (`scenarios/rail-event-reads.md`); P10 holds.

Found on Dev 0.1.0-dev.38106: a Rail row's `○ #2` did not appear when Todo 2 became a blocker, and stayed after both Todos were deleted, until another change reached the Rail. AW1 says a change of waits reaches the App by the Rail's existing events; a change of a Todo blocker does not send one while the Agent's Status stays the same.

**RWE1 every change of an Agent's waits sends one `rail.changed`.** Given an Agent whose node on `rail.tree` lists its waits (AW1), when its list changes by any of these causes, then one `rail.changed` is sent for that change and the next `rail.tree` lists the new waits, with the Agent's Status unchanged: a Todo blocker added, removed, completed, reopened, deleted, or the blocked Todo moved to another owner (the old owner loses the wait, the new one gains it); a wake opened, fired or ended; an ask sent, answered or ended; a Claude Code background shell or background Agent started or finished. A change that leaves the list as it was sends none. Tests: `rwe1_each_cause_of_a_wait_change_sends_one_rail_changed_and_lists_the_new_waits` (table, one row per cause above, plus a no-change row that sends none) in `crates/rupd/tests/`, on the real Daemon and the fake `claude` with no sleep.

**RWE2 the Rail row shows the wait without any other Rail change.** Given the App's Rail store attached to a real Daemon and an Agent's Todo, when the Todo gets a blocker, then the row's waits include `#<blocker>` after that one event and no other; when every Todo of the Agent is deleted, then the row's waits no longer include it. Test: `rwe2_a_blocker_added_and_both_todos_deleted_change_the_row_with_no_other_event` in `apps/desktop/src/state/` over the real client.

**RWE3 the Rail does not poll for waits.** Given an Agent whose waits do not change, when time passes, then the Daemon and the App make no `rail.tree` call and no timer reads Todos for it. Test: `rwe3_an_idle_rail_makes_no_rail_tree_call` in `crates/rupd/tests/`, counting calls through `daemon.busy` (RT8881b's harness), with no sleep beyond one idle batch (P10).

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p rupd -E 'test(rwe)'` | exit 0, RWE1 and RWE3 selected | command, exit code, failed test or missing selection |
| `pnpm --filter desktop exec vitest run -t rwe2` | exit 0 | command, exit code, failed test |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
