# Red main after live engine limits

Module: `crates/rupd/`

Scope: `crates/rupd/src/quota_route.rs`, `crates/agents/src/limits.rs`, `docs/timers.md`, the fake `claude` stand-ins under `crates/rup/tests/` and `crates/rupd/tests/support/`, `crates/agents/tests/scenarios/door.rs`, and the nine tests of #11320. No `.github/workflows/` except `check.yml`, no `.agents/`. Source: #11320, where `check` run 50672818001 failed `rust 1`, `rust 2`, `rust 4` and `rust 5` at once; PR #11272 (AR6-AR10, live engine limits) and PR #11237 (AX11208c, `agent.stop` answers a `StopReply`) merged in the window before the first red `main` run 50671542038.

## Checks on main

1. Live limits: `scenarios/auto-route.md`, headings AR6-AR10 (`Daemon::start_limits`, `read_limits_every`, `agents::limits::run`).
2. Timer list: `crates/rupd/tests/ic8900e_timers.rs`, `ic8900e_every_timer_loop_is_listed`, and `docs/timers.md`.
3. Spawn helper: `crates/rpc/src/busy.rs`, `cs8908b_command_is_spawned_only_by_the_helper`.
4. Agent stop reply: `scenarios/agents.md` and the `AX11208c` heading it cites; `contracts::agent::StopReply`.

## Acceptance

**RM11320a the limit read is not a launch.** Given a Daemon whose Engine binary is a test stand-in, when `start_limits` runs its first read (`claude -p /usage`), then the read is answered without a start record: `launches.jsonl` of `crates/rupd/tests/support/fake_claude.txt`, `starts` of the `g2g` fake and the Agent count of `agents_other_than_job` hold only real Agent starts, so `a5717a_surviving_attempt_retains_automatic_message_admission` and `a5717b_surviving_attempt_without_input_keeps_waiting` see one start, `cc9_a_report_between_the_stop_and_the_start_starts_no_fresh_agent` sees none other than the Job, and `g2g_the_spawn_run_starts_ten_agents_per_mode` sees twenty (asserted in those four tests, each of which keeps its assertion).

**RM11320b the shutdown wait sees only stops.** Given `shutdown::d9_workstream_removal_keeps_finite_shutdown_waits_within_the_app_bound`, which read request byte 82 (`R`) where it expects 83 (`S`) in run 50672818001, when sixteen Agents of a removed Workstream stop, then the sixteen connections its listener accepts are the sixteen stops; the PR names what sent the other request (the limit read's stand-in or another merge) and removes it there (asserted in that test, unweakened).

**RM11320c the probe spawns through the helper.** Given `crates/agents/src/limits.rs`, when `cs8908b_command_is_spawned_only_by_the_helper` scans the sources, then the read starts its child through `rpc::busy::command` and the scan names no other spawn (asserted in that test).

**RM11320d the probe loop is a listed timer.** Given `read_limits_every` in `crates/rupd/src/quota_route.rs`, when `ic8900e_every_timer_loop_is_listed` runs, then `docs/timers.md` has one row for the file with its period (600 s) and its wake (a first read, then each tick while an Agent works), and no listed row lacks a loop (asserted in that test).

**RM11320e agent.stop on a workstream answers the typed reply.** Given a Workstream that is neither an Agent nor a Door, when `agent.stop` runs, then it answers `{}` (`StopReply::default()`), per AX11208c, and an unknown id answers `NOT_FOUND`; the test's expectation follows the contract (asserted in `a7_stop_only_applies_to_agents_and_doors`, which keeps its `NOT_FOUND` and workstream checks).

**RM11320f one fold per failed read holds under load.** Given `wf8928m_a_failed_first_read_opens_no_second_fold_for_the_waiters`, which passes alone and failed with four folds in run 50672818001, when the four waiters of a failed first read join, then one fold opens whatever the runner's load and whatever the limit read is doing; the PR names the cause it found (a clock or task-order race, or the limit read) and fixes it there (asserted in that test, run 20 times in a row beside the other `agents` tests, with the count and the command in the PR body).

**RM11320g nothing is weakened.** Given the PR, when its diff is read, then none of the nine tests of #11320 is skipped, deleted, retried or given a wider bound, and the AR6-AR10 behavior is unchanged (policy; observer: the diff).
