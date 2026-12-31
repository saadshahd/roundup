# Readers use published values

Module: `crates/agents` (`src/rail_view.rs`, `src/run_view_reads.rs`, `src/rail/report_hint.rs`, `src/store.rs`, `src/rail/reader.rs`), `crates/rupd` (`src/route/gates.rs`). Ids: PV11667a–PV11667e. Work order: [#11667](https://github.com/saadshahd/roundup/issues/11667). Terms: Daemon, Rail, Agent, Terminal (`GLOSSARY.md`). Principles: P17 (rules 1 and 2).

Today every keystroke takes the `runs` lock in `terminal_writer`, and `agent_of_peer`, `running_programs`, `agent.tree` and the revision queue behind writers. After each command that changes it, the writer publishes one `RailView` through an `ArcSwap` (arc-swap 1.9.5); the readers load it. No public RPC or contract changes. The test names below are implementation acceptance, not claims that tests already exist.

## Checks on main

1. `crates/rupd/src/route/gates.rs`, `terminal_writer`: the pid lookup that gates a write's Actor.
2. `crates/agents/src/rail_view.rs`, `agent_of_peer`, `running_programs`, `tree`, `presented_tree`, `revision` and `undelivered_prompts`: the readers that take `runs` or the `undelivered` mutex.
3. `crates/agents/src/rail/report_hint.rs` and `rail.rs`: the `undelivered_rev` atomic the cache keys on.
4. `scenarios/hot-method-locks.md`, HM8660a–HM8660c and `scenarios/effects-after-guard.md`, AE11666a–AE11666d: the reply bounds this extends from `agent.tree` to keystrokes. #11666 is closed, so this is free to run.
5. `scenarios/perf-keystroke-setup.md` and `PRINCIPLES.md` P17.O5: the 16 ms keystroke budget.

**PV11667a a keystroke never waits for `runs`.** Given the `runs` lock held for 1 s, when one terminal write arrives from the user's connection, then it returns in under 16 ms and the bytes reach the Terminal. `terminal_writer` finds the Actor from the published pid to Agent table and takes neither `runs` nor the Terminal table through it. Test: `pv11667a_a_terminal_write_returns_while_runs_is_held`, in `crates/rupd/tests/`, holding `runs` on a thread for 1 s and timing the write.

**PV11667b the other readers load the view.** Given the `runs` lock held for 1 s, when `agent_of_peer`, `running_programs`, `agent.tree` and the revision are read, then each returns in under 16 ms with the values the last published view holds. `Shared` publishes an `ArcSwap<RailView>` (pid to Agent, id to slot summary, the tree, the revision) after each command that changes any of them, before that command replies. The `undelivered` mutex cache and its `undelivered_rev` atomics are deleted, and `undelivered_prompts` reads the view (P17 rule 2: the writer updates the value in the same step). Test: `pv11667b_readers_answer_while_runs_is_held`, table-driven over the four in `crates/agents/src/rail_view/tests.rs`; `ms1_a_second_rail_tree_does_not_rerun_undelivered_prompts` keeps its clause against the view.

**PV11667c a command's own reply shows its write.** Given a command that changes the view (an Agent starts, ends, is removed, or its undelivered cause changes), when its reply reaches the caller, then a read the caller makes next sees that change; a call that needs its own write gets it in the command's reply, never from the view. Publishing happens before the reply, so `terminal_writer` called from a process of an Agent whose `agent.start` or end just returned gates by the pid table after that command, never before it. Test: `pv11667c_a_write_is_visible_in_its_own_reply`, in `crates/agents/src/rail_view/tests.rs`, table-driven over start, end, removal and an undelivered cause change, each asserting the view after the call returns equals a fresh read under `runs`.

**PV11667d the view equals the Rail after any command order.** Given random command orders, when each command returns, then the published view equals a fresh build from the Rail and `runs`, and a reader never sees a view with a pid whose Agent has ended. Test: `pv11667d_the_view_equals_a_fresh_build_after_any_command_order`, a `proptest` (installed) over random command orders in `crates/agents/src/rail_view/tests.rs`. Policy: the PR's `Reuse:` section names arc-swap 1.9.5 (one dependency) against evmap (eventual refresh, two copies for about 25 rows) and imbl (cloning 25 rows costs less than the dependency).

**PV11667e a publish holds `rail` and `runs` only to copy them.** Given a publish whose view is still being built, when a caller takes `rail` or `runs`, then it gets them without waiting. The view being built holds the values and the revision from when it took them, and the next publish holds a later write. A publish that finds `runs` held by another returns without waiting, the release publishes, and a settled row woken meanwhile still sends `RailChanged`. The build reads through a second, read-only connection in one read transaction. A transcript read that changes nothing publishes nothing. Tests: `pv11667e_an_unchanged_transcript_read_publishes_nothing`, `pv11667e_a_change_during_a_view_build_waits_for_the_next_view` and `pv11667e_a_publish_never_waits_for_runs_and_loses_no_wake`, in `crates/agents/src/rail_view/tests.rs`.

## Verification

Policy: in-memory fixtures and lock holds, no child process, PTY, browser or real vendor. Mergeable alone under today's mutexes; one owner thread for Rail and runs is another work order (#11668).

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p agents --lib -E 'test(pv11667)'` | exit 0, ids PV11667b–PV11667e selected | command, exit code, failed test or missing selection |
| `cargo nextest run -p rupd -E 'test(pv11667a)'` | exit 0, PV11667a selected | command, exit code, failed test or missing selection |
