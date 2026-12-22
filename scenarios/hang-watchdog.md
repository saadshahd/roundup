# Hang watchdog

Module: `crates/rupd` (`src/watchdog.rs`, `src/start.rs`), `crates/agents` (`src/locks.rs`). Ids: HW11669a–HW11669c. Work order: [#11669](https://github.com/saadshahd/roundup/issues/11669). Terms: Daemon, Rail, Agent, Terminal, Project (`GLOSSARY.md`). Principles: P9.

Today a hung Daemon leaves no trace, and after the App quits it stays behind and keeps the Project's `rupd.lock`. These clauses add one plain thread that takes no lock. No public RPC or contract changes. The 30 s bound is longer than any honest hold only once AE11666c (`scenarios/effects-after-guard.md`) has moved a removal's git work out of the locks, so this work merges after #11666.

## Checks on main

1. `crates/rupd/src/start.rs`, `start` and `SHUTDOWN_BOUND`: the bound covers the runtime's shutdown after `run` returns, never `run` itself.
2. `crates/agents/src/rail_view.rs`, `rail`, `runs` and `agent_lock`: every blocking take of the Rail and runs locks passes here.
3. `crates/rupd/src/data.rs`, `lock_project`: the flock the operating system frees when the Daemon's process ends.
4. `crates/rupd/tests/d1_attached.rs`, `rl1b_an_attached_daemon_exits_within_its_bound_while_a_blocking_task_hangs`: the neighbour for a hung blocking task.
5. `scenarios/idle-polls.md`: nothing ticks while its work is stopped.

**HW11669a a hang leaves a crash report.** Given a caller waiting for the Rail lock or the runs lock, when nobody takes that lock for 30 s, then the Daemon writes one line to its log and stderr that names the lock and how many callers wait, and aborts, so macOS writes a crash report with every thread's stack. A log or stderr that cannot be written delays the abort by at most 1 s. Tests: `hw11669a_a_held_rail_aborts_the_daemon_and_names_the_lock` (`crates/rupd/tests/hw11669_hang_watchdog.rs`). Policy: the PR body names the crash report one abort on a Mac wrote.

**HW11669b a closed stdin always ends the Daemon.** Given `rupd <project> --attached` whose stop does not finish, when 30 s have passed since its stdin closed, then the process ends and a second Daemon can take `rupd.lock`. Tests: `hw11669b_a_held_daemon_ends_and_frees_the_project_when_stdin_closes` (`crates/rupd/tests/hw11669_hang_watchdog.rs`), `hw11669b_a_stop_past_its_bound_ends_while_the_locks_still_move` (`crates/rupd/src/watchdog.rs`).

**HW11669c a busy or idle Daemon is left alone.** Given callers that wait while the lock still changes hands, or a lock held with nobody waiting, when any time passes, then the Daemon goes on. A Mac asleep adds nothing to the count: the thread counts its own ticks. With nobody waiting and stdin open the thread is parked and wakes for nothing. Tests: `hw11669c_a_lock_that_still_moves_never_counts_as_a_hang` (`crates/rupd/src/watchdog.rs`), `hw11669c_only_a_wait_wakes_the_watcher` (`crates/agents/src/locks.rs`).

## Verification

| Command | Pass | Failure row, one per failure |
|---|---|---|
| `cargo nextest run -p rupd -p agents -E 'test(hw11669)'` | exit 0, all five tests selected | command, exit code, failed test or missing selection |
| `loop/rules.sh scenario-ids` | exit 0 | command, exit code, duplicate heading |
| `loop/rules.sh vocab` | exit 0 | command, exit code, offending name |
